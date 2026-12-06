#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

use dengjen_tts::{
    default_batch_size, AudioOutputConfig, DengjenSpeechStreamBatched, DengjenSpeechStreamLazy,
    DengjenSpeechStreamParallel, DengjenSpeechSynthesizer,
};
use dengjen_tts_core::{
    read_ignoring_poison, write_ignoring_poison, CancellationToken, DengjenAudioResult,
    DengjenError, DengjenModel, DengjenResult, SynthesisConfig,
};
use dengjen_voice_loader::load_voice;
mod auth;
mod error;
mod limits;
mod log_text;
mod recognition;
mod startup;
mod voice_roots;
mod voices;

use grpc::dengjen_grpc_server::{DengjenGrpc, DengjenGrpcServer};
use std::collections::HashMap;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tokio_stream::{Stream, StreamExt};
use tonic::service::interceptor::InterceptedService;
use tonic::service::Interceptor;
use tonic::transport::Server;
use tonic::{Request, Response, Status};
use xxhash_rust::xxh3::xxh3_64;

use auth::Authenticator;
use error::DengjenGrpcError;
use limits::Limits;
use log_text::escaped;
use recognition::{pcm_s16le_to_f32, RecognitionError, Transcriber};
use startup::{
    init_ort_environment, listening_announcement, log_authentication_mode, resolve_listen_port,
    setup_logging, with_authentication,
};
use voice_roots::{vetted_config, VoiceRoots};
use voices::VoiceStore;

const DEFAULT_DENGJEN_GRPC_SERVER_PORT: u16 = 49314;

type DengjenGrpcResult<T> = Result<T, DengjenGrpcError>;

#[allow(clippy::double_must_use)]
pub mod grpc {
    tonic::include_proto!("dengjen_grpc");
}

fn catalogue_voice(voice: dengjen_voices::Voice) -> grpc::CatalogueVoice {
    grpc::CatalogueVoice {
        total_bytes: voice.total_bytes(),
        key: voice.key,
        name: voice.name,
        language_code: voice.language.code,
        language_family: voice.language.family,
        quality: voice.quality,
        num_speakers: voice.num_speakers,
    }
}

fn installed_voice_info(voice: dengjen_voices::InstalledVoice) -> grpc::InstalledVoiceInfo {
    grpc::InstalledVoiceInfo {
        key: voice.key,
        model_type: voice.model_type,
        name: voice.name,
        language: voice.language,
        description: voice.description,
    }
}

/// A loaded voice, backed by a speech synthesizer wrapping some `DengjenModel`.
struct Voice(Arc<DengjenSpeechSynthesizer>);

impl Voice {
    fn new(model: Arc<dyn DengjenModel + Send + Sync>) -> DengjenResult<Self> {
        Ok(Self(Arc::new(DengjenSpeechSynthesizer::new(model)?)))
    }

    /// `DengjenSpeechSynthesizer` implements `DengjenModel` by delegating to the
    /// wrapped model, so the synthesizer itself can stand in as the model reference.
    fn model_ref(&self) -> &dyn DengjenModel {
        self.synth_ref()
    }

    fn synth_ref(&self) -> &DengjenSpeechSynthesizer {
        &self.0
    }
}

/// Registry of loaded voices, keyed by voice key.
struct DengjenGrpcService(
    RwLock<HashMap<String, Voice>>,
    Capacity,
    Option<Arc<dyn Transcriber>>,
    Option<Arc<dyn VoiceStore>>,
    VoiceRoots,
);

/// Server-wide caps plus the semaphore that enforces the concurrency cap.
struct Capacity {
    limits: Limits,
    synthesis: Arc<Semaphore>,
    recognition: Arc<Semaphore>,
    installs: Arc<Semaphore>,
}

impl DengjenGrpcService {
    #[cfg(test)]
    fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    fn with_limits(limits: Limits) -> Self {
        let synthesis = Arc::new(Semaphore::new(limits.max_concurrent_synthesis));
        let recognition = Arc::new(Semaphore::new(limits.max_concurrent_recognition));
        let installs = Arc::new(Semaphore::new(limits.max_concurrent_installs));
        Self(
            RwLock::new(HashMap::new()),
            Capacity {
                limits,
                synthesis,
                recognition,
                installs,
            },
            None,
            None,
            VoiceRoots::default(),
        )
    }

    fn with_voice_roots(mut self, roots: VoiceRoots) -> Self {
        self.4 = roots;
        self
    }

    fn with_transcriber(mut self, transcriber: Option<Arc<dyn Transcriber>>) -> Self {
        self.2 = transcriber;
        self
    }

    fn with_voice_store(mut self, store: Option<Arc<dyn VoiceStore>>) -> Self {
        self.3 = store;
        self
    }

    fn voice_store(&self) -> DengjenGrpcResult<Arc<dyn VoiceStore>> {
        self.3.clone().ok_or_else(|| {
            DengjenGrpcError::FailedPrecondition("No voice catalogue is configured".to_string())
        })
    }

    fn transcriber(&self) -> DengjenGrpcResult<Arc<dyn Transcriber>> {
        self.2.clone().ok_or_else(|| {
            if cfg!(feature = "stt") {
                DengjenGrpcError::FailedPrecondition(
                    "No speech recognition model is configured".to_string(),
                )
            } else {
                DengjenGrpcError::Unimplemented(
                    "This build does not include speech recognition".to_string(),
                )
            }
        })
    }

    fn acquire_recognition_permit(&self) -> DengjenGrpcResult<OwnedSemaphorePermit> {
        Arc::clone(&self.1.recognition)
            .try_acquire_owned()
            .map_err(|_| {
                DengjenGrpcError::ResourceExhausted(format!(
                    "Too many concurrent recognitions; the limit is {}",
                    self.1.limits.max_concurrent_recognition
                ))
            })
    }

    fn check_text_size(&self, text: &str) -> DengjenGrpcResult<()> {
        let max = self.1.limits.max_text_bytes;
        if text.len() > max {
            return Err(DengjenGrpcError::InvalidArgument(format!(
                "Request text is {} bytes; the limit is {max} bytes",
                text.len()
            )));
        }
        Ok(())
    }

    fn acquire_install_permit(&self) -> DengjenGrpcResult<OwnedSemaphorePermit> {
        Arc::clone(&self.1.installs)
            .try_acquire_owned()
            .map_err(|_| {
                DengjenGrpcError::ResourceExhausted(format!(
                    "Too many concurrent voice installs; the limit is {}",
                    self.1.limits.max_concurrent_installs
                ))
            })
    }

    fn acquire_synthesis_permit(&self) -> DengjenGrpcResult<OwnedSemaphorePermit> {
        Arc::clone(&self.1.synthesis)
            .try_acquire_owned()
            .map_err(|_| {
                DengjenGrpcError::ResourceExhausted(format!(
                    "Too many concurrent synthesis tasks; the limit is {}",
                    self.1.limits.max_concurrent_synthesis
                ))
            })
    }

    /// Derives a stable voice key from a canonicalized config path.
    fn voice_key_of(canonical_path: &std::path::Path) -> String {
        format!(
            "{:016x}",
            xxh3_64(canonical_path.to_string_lossy().as_bytes())
        )
    }

    #[cfg(test)]
    fn voice_key_for_path(config_path: &std::path::Path) -> DengjenGrpcResult<String> {
        let canonical_path = config_path.canonicalize().map_err(|source| {
            DengjenGrpcError::VoiceNotFound(format!(
                "Could not resolve config path `{}`: {source}",
                config_path.display()
            ))
        })?;
        Ok(Self::voice_key_of(&canonical_path))
    }

    /// The voice key and the vetted canonical config path; load that path, not the requested one.
    fn resolve_voice_key(
        roots: &VoiceRoots,
        config_path: &std::path::Path,
    ) -> DengjenGrpcResult<(String, PathBuf)> {
        let canonical = vetted_config(config_path, roots).map_err(|reason| {
            DengjenGrpcError::VoiceNotFound(format!(
                "Config file `{}` was refused: {reason}",
                config_path.display()
            ))
        })?;
        Ok((Self::voice_key_of(&canonical), canonical))
    }

    fn cached_voice_info(
        &self,
        voice_key: &str,
    ) -> Option<DengjenGrpcResult<grpc::VoiceDescriptor>> {
        let voices = read_ignoring_poison(&self.0);
        let voice = voices.get(voice_key)?;
        Some(self.build_voice_info(voice_key.to_string(), voice.model_ref()))
    }

    /// Registers `model` under `voice_key`; a voice a concurrent load registered first wins.
    fn register_voice(
        &self,
        voice_key: String,
        model: Arc<dyn DengjenModel + Send + Sync>,
    ) -> DengjenGrpcResult<grpc::VoiceDescriptor> {
        let candidate = Voice::new(model)?;
        let mut voices = write_ignoring_poison(&self.0);
        if !voices.contains_key(&voice_key) && voices.len() >= self.1.limits.max_voices {
            return Err(DengjenGrpcError::ResourceExhausted(format!(
                "Too many loaded voices; the limit is {}",
                self.1.limits.max_voices
            )));
        }
        let voice = voices.entry(voice_key.clone()).or_insert(candidate);
        self.build_voice_info(voice_key, voice.model_ref())
    }

    #[cfg(test)]
    fn load_voice_from_config(
        &self,
        config_path: PathBuf,
    ) -> DengjenGrpcResult<grpc::VoiceDescriptor> {
        let (voice_key, vetted_path) = Self::resolve_voice_key(&self.4, &config_path)?;
        if let Some(info) = self.cached_voice_info(&voice_key) {
            return info;
        }
        let model = load_voice(&vetted_path)?;
        log::info!(
            "Loaded Vits voice from: `{}`. Voice key: {}",
            config_path.display(),
            voice_key
        );
        self.register_voice(voice_key, model)
    }

    fn lookup_synth(&self, voice_key: &str) -> DengjenGrpcResult<Arc<DengjenSpeechSynthesizer>> {
        let voices = read_ignoring_poison(&self.0);
        let voice = voices.get(voice_key).ok_or_else(|| {
            DengjenGrpcError::VoiceNotFound(format!(
                "A voice with the key `{}` has not been loaded",
                voice_key
            ))
        })?;
        Ok(Arc::clone(&voice.0))
    }

    fn build_voice_info(
        &self,
        voice_key: String,
        model: &(impl DengjenModel + ?Sized),
    ) -> DengjenGrpcResult<grpc::VoiceDescriptor> {
        let audio_info = model.audio_output_info()?;
        let speakers = model.get_speakers()?.cloned().unwrap_or_default();
        let language = model.get_language()?;
        let synth_options = Self::synth_options_from_default_config(model)?;
        Ok(grpc::VoiceDescriptor {
            voice_key,
            synthesis_options: Some(synth_options),
            language,
            speakers,
            audio: Some(grpc::AudioFormat {
                sample_rate: audio_info.sample_rate as u32,
                num_channels: audio_info.num_channels as u32,
                sample_width: audio_info.sample_width as u32,
            }),
            supports_streaming_output: Some(model.supports_streaming_output()),
            quality: None,
        })
    }

    fn synth_options_from_synthesis_config(
        model: &(impl DengjenModel + ?Sized),
        config: &SynthesisConfig,
        on_unset_speaker: impl FnOnce() -> DengjenGrpcResult<Option<String>>,
    ) -> DengjenGrpcResult<grpc::SynthesisSettings> {
        let speaker = match config.speaker {
            Some(ref speaker_id) => model.speaker_id_to_name(speaker_id)?,
            None => on_unset_speaker()?,
        };
        let piper_config = dengjen_tts_piper::PiperSynthesisConfig::from(config);
        let named_keys = [
            dengjen_tts_piper::synth_config::LENGTH_SCALE,
            dengjen_tts_piper::synth_config::NOISE_SCALE,
            dengjen_tts_piper::synth_config::NOISE_W,
        ];
        let scale_if_set =
            |key: &str, value: f32| config.parameters.contains_key(key).then_some(value);
        let parameters = config
            .parameters
            .iter()
            .filter(|(key, _)| !named_keys.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), *value))
            .collect();
        Ok(grpc::SynthesisSettings {
            speaker,
            length_scale: scale_if_set(
                dengjen_tts_piper::synth_config::LENGTH_SCALE,
                piper_config.length_scale,
            ),
            noise_scale: scale_if_set(
                dengjen_tts_piper::synth_config::NOISE_SCALE,
                piper_config.noise_scale,
            ),
            noise_w: scale_if_set(
                dengjen_tts_piper::synth_config::NOISE_W,
                piper_config.noise_w,
            ),
            parameters,
        })
    }

    fn synth_options_for_configless_backend(
        on_unset_speaker: impl FnOnce() -> DengjenGrpcResult<Option<String>>,
    ) -> DengjenGrpcResult<grpc::SynthesisSettings> {
        Ok(grpc::SynthesisSettings {
            speaker: on_unset_speaker()?,
            length_scale: None,
            noise_scale: None,
            noise_w: None,
            parameters: std::collections::HashMap::new(),
        })
    }

    fn synth_options_from_default_config(
        model: &(impl DengjenModel + ?Sized),
    ) -> DengjenGrpcResult<grpc::SynthesisSettings> {
        match model.get_default_synthesis_config()? {
            Some(config) => Self::synth_options_from_synthesis_config(model, &config, || {
                Ok(Some("Default".to_string()))
            }),
            None => Self::synth_options_for_configless_backend(|| Ok(Some("Default".to_string()))),
        }
    }

    fn synth_options_from_model(
        model: &(impl DengjenModel + ?Sized),
    ) -> DengjenGrpcResult<grpc::SynthesisSettings> {
        match model.get_fallback_synthesis_config()? {
            Some(config) => Self::synth_options_from_synthesis_config(model, &config, || {
                Ok(model.speaker_id_to_name(&0)?)
            }),
            None => {
                Self::synth_options_for_configless_backend(|| Ok(model.speaker_id_to_name(&0)?))
            }
        }
    }

    fn lookup_synth_options(&self, voice_key: &str) -> DengjenGrpcResult<grpc::SynthesisSettings> {
        let voices = read_ignoring_poison(&self.0);
        let voice = voices.get(voice_key).ok_or_else(|| {
            DengjenGrpcError::VoiceNotFound(format!(
                "A voice with the key `{}` has not been loaded",
                voice_key
            ))
        })?;
        Self::synth_options_from_model(voice.model_ref())
    }

    fn apply_synth_options(
        &self,
        voice_key: &str,
        synth_opts: grpc::SynthesisSettings,
    ) -> DengjenGrpcResult<grpc::SynthesisSettings> {
        let voices = read_ignoring_poison(&self.0);
        let voice = voices.get(voice_key).ok_or_else(|| {
            DengjenGrpcError::VoiceNotFound(format!(
                "A voice with the key `{}` has not been loaded",
                voice_key
            ))
        })?;
        let model = voice.model_ref();
        let mut new_config = model.get_fallback_synthesis_config()?.unwrap_or_default();
        if let Some(speaker_name) = &synth_opts.speaker {
            if let Some(speaker_id) = model.speaker_name_to_id(speaker_name)? {
                new_config.speaker = Some(speaker_id);
            }
        }
        new_config.parameters.extend(synth_opts.parameters);
        if let Some(length_scale) = synth_opts.length_scale {
            new_config.parameters.insert(
                dengjen_tts_piper::synth_config::LENGTH_SCALE.to_string(),
                length_scale,
            );
        }
        if let Some(noise_scale) = synth_opts.noise_scale {
            new_config.parameters.insert(
                dengjen_tts_piper::synth_config::NOISE_SCALE.to_string(),
                noise_scale,
            );
        }
        if let Some(noise_w) = synth_opts.noise_w {
            new_config.parameters.insert(
                dengjen_tts_piper::synth_config::NOISE_W.to_string(),
                noise_w,
            );
        }
        model.set_fallback_synthesis_config(&new_config)?;
        Self::synth_options_from_model(model)
    }
}

async fn run_blocking<T, F>(work: F) -> DengjenGrpcResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> DengjenGrpcResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(work).await.map_err(|e| {
        DengjenGrpcError::DengjenError(DengjenError::OperationError(format!(
            "Blocking task failed: {e}"
        )))
    })?
}

fn load_failure_line(config_path: &std::path::Path, err: &DengjenGrpcError) -> String {
    format!(
        "LoadVoice failed for `{}`: {}",
        escaped(config_path.display()),
        escaped(err)
    )
}

/// Logs the detailed cause server-side. A missing, refused, unreadable, invalid or failing config
/// returns one status and text; other errors, such as `ResourceExhausted`, pass through.
fn sanitize_load_error(config_path: &std::path::Path, err: DengjenGrpcError) -> DengjenGrpcError {
    log::warn!("{}", load_failure_line(config_path, &err));
    match err {
        DengjenGrpcError::VoiceNotFound(_) | DengjenGrpcError::DengjenError(_) => {
            DengjenGrpcError::VoiceNotFound("The voice could not be loaded".to_string())
        }
        other => other,
    }
}

fn narrow_prosody_value(name: &str, value: u32) -> Result<u8, String> {
    u8::try_from(value)
        .ok()
        .filter(|&v| v <= 100)
        .ok_or_else(|| format!("`{name}` must be in the range 0-100, got {value}"))
}

fn output_config_from_prosody(
    args: Option<grpc::ProsodyControls>,
) -> Result<Option<AudioOutputConfig>, String> {
    let Some(args) = args else {
        return Ok(None);
    };
    Ok(Some(AudioOutputConfig {
        rate: args
            .rate
            .map(|v| narrow_prosody_value("rate", v))
            .transpose()?,
        volume: args
            .volume
            .map(|v| narrow_prosody_value("volume", v))
            .transpose()?,
        pitch: args
            .pitch
            .map(|v| narrow_prosody_value("pitch", v))
            .transpose()?,
        appended_silence_ms: args.appended_silence_ms,
    }))
}

#[cfg(test)]
mod prosody_tests;

fn drain_stream_into_channel<Chunk, Message>(
    stream: impl Iterator<Item = DengjenResult<Chunk>>,
    tx: mpsc::Sender<Result<Message, Status>>,
    to_message: impl Fn(Chunk) -> Message,
) {
    for chunk_result in stream {
        let chunk = match chunk_result {
            Ok(chunk) => chunk,
            Err(e) => {
                tx.blocking_send(Err(DengjenGrpcError::from(e).into())).ok();
                return;
            }
        };
        if tx.blocking_send(Ok(to_message(chunk))).is_err() {
            return;
        }
    }
}

enum SynthesisStream {
    Lazy(DengjenSpeechStreamLazy),
    Parallel(DengjenSpeechStreamParallel),
    Batched(DengjenSpeechStreamBatched),
}

impl Iterator for SynthesisStream {
    type Item = DengjenAudioResult;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Lazy(stream) => stream.next(),
            Self::Parallel(stream) => stream.next(),
            Self::Batched(stream) => stream.next(),
        }
    }
}

fn resolve_batch_size(batch_size: Option<u32>) -> DengjenGrpcResult<std::num::NonZeroUsize> {
    match batch_size {
        None => Ok(default_batch_size()),
        // `usize` is >= 32 bits on every target this crate builds for, so this never truncates.
        Some(n) => std::num::NonZeroUsize::new(n as usize).ok_or_else(|| {
            DengjenError::InvalidConfiguration("batch_size must be greater than zero".to_string())
                .into()
        }),
    }
}

fn build_synthesis_stream(
    synth: &DengjenSpeechSynthesizer,
    text: String,
    output_config: Option<AudioOutputConfig>,
    mode: grpc::SynthesisMode,
    batch_size: Option<u32>,
) -> DengjenGrpcResult<SynthesisStream> {
    match mode {
        grpc::SynthesisMode::ModeUnspecified | grpc::SynthesisMode::ModeLazy => Ok(
            SynthesisStream::Lazy(synth.synthesize_lazy(text, output_config)?),
        ),
        grpc::SynthesisMode::ModeParallel => Ok(SynthesisStream::Parallel(
            synth.synthesize_parallel(text, output_config)?,
        )),
        grpc::SynthesisMode::ModeBatched => {
            let batch_size = resolve_batch_size(batch_size)?;
            Ok(SynthesisStream::Batched(synth.synthesize_batched(
                text,
                output_config,
                batch_size,
            )?))
        }
    }
}

#[cfg(feature = "espeak")]
fn espeak_ng_version() -> String {
    dengjen_espeak_phonemizer::library_version().unwrap_or_default()
}

#[cfg(not(feature = "espeak"))]
fn espeak_ng_version() -> String {
    String::new()
}

#[tonic::async_trait]
impl DengjenGrpc for DengjenGrpcService {
    async fn get_dengjen_version(
        &self,
        _request: Request<grpc::Empty>,
    ) -> Result<Response<grpc::Version>, Status> {
        Ok(Response::new(grpc::Version {
            version: env!("CARGO_PKG_VERSION").into(),
            espeak_ng_version: espeak_ng_version(),
        }))
    }

    async fn load_voice(
        &self,
        request: Request<grpc::VoiceConfigLocation>,
    ) -> Result<Response<grpc::VoiceDescriptor>, Status> {
        let config_path = PathBuf::from(request.into_inner().path);
        let (voice_key, vetted_path) = {
            let (key_path, roots) = (config_path.clone(), self.4.clone());
            run_blocking(move || DengjenGrpcService::resolve_voice_key(&roots, &key_path))
                .await
                .map_err(|e| sanitize_load_error(&config_path, e))?
        };
        if let Some(info) = self.cached_voice_info(&voice_key) {
            return Ok(Response::new(info?));
        }
        let permit = self.acquire_synthesis_permit()?;
        let model = run_blocking(move || {
            let _permit = permit;
            load_voice(&vetted_path).map_err(DengjenGrpcError::from)
        })
        .await
        .map_err(|e| sanitize_load_error(&config_path, e))?;
        log::info!(
            "Loaded Vits voice from: `{}`. Voice key: {}",
            escaped(config_path.display()),
            voice_key
        );
        Ok(Response::new(self.register_voice(voice_key, model)?))
    }

    async fn get_voice_info(
        &self,
        request: Request<grpc::VoiceRef>,
    ) -> Result<Response<grpc::VoiceDescriptor>, Status> {
        let voice_key = request.into_inner().voice_key;
        let voices = read_ignoring_poison(&self.0);
        let voice = voices.get(&voice_key).ok_or_else(|| {
            DengjenGrpcError::VoiceNotFound(format!(
                "A voice with the key `{}` has not been loaded",
                voice_key
            ))
        })?;
        let voice_info = self.build_voice_info(voice_key, voice.model_ref())?;
        Ok(Response::new(voice_info))
    }

    async fn get_synthesis_options(
        &self,
        request: Request<grpc::VoiceRef>,
    ) -> Result<Response<grpc::SynthesisSettings>, Status> {
        let voice_key = request.into_inner().voice_key;
        let synth_opts = self.lookup_synth_options(&voice_key)?;
        Ok(Response::new(synth_opts))
    }

    async fn set_synthesis_options(
        &self,
        request: Request<grpc::VoiceSynthesisSettings>,
    ) -> Result<Response<grpc::SynthesisSettings>, Status> {
        let req = request.into_inner();
        let synth_opts = req
            .synthesis_options
            .ok_or_else(|| Status::invalid_argument("No synthesis options provided"))?;
        let new_synth_opts = self.apply_synth_options(&req.voice_key, synth_opts)?;
        Ok(Response::new(new_synth_opts))
    }

    type SynthesizeUtteranceStream = ReceiverStream<Result<grpc::SynthesisChunk, Status>>;
    async fn synthesize_utterance(
        &self,
        request: Request<grpc::SynthesisRequest>,
    ) -> Result<Response<Self::SynthesizeUtteranceStream>, Status> {
        let req = request.into_inner();
        let output_config =
            output_config_from_prosody(req.prosody).map_err(Status::invalid_argument)?;
        let mode = grpc::SynthesisMode::try_from(req.synthesis_mode).map_err(|_| {
            Status::invalid_argument(format!(
                "Unrecognized synthesis_mode value: {}",
                req.synthesis_mode
            ))
        })?;
        let batch_size = req.batch_size;
        // Validate eagerly for `ModeBatched` so a `batch_size: Some(0)` request fails before a
        // `Response`/blocking-pool thread is ever handed out; other modes ignore `batch_size`
        // and stay unvalidated, matching `build_synthesis_stream`'s dispatch above.
        if mode == grpc::SynthesisMode::ModeBatched {
            resolve_batch_size(batch_size)?;
        }
        self.check_text_size(&req.text)?;
        let synth = self.lookup_synth(&req.voice_key)?;
        let permit = self.acquire_synthesis_permit()?;

        let (tx, rx) = mpsc::channel(512);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let dengjen_stream =
                match build_synthesis_stream(&synth, req.text, output_config, mode, batch_size) {
                    Ok(stream) => stream,
                    Err(e) => {
                        tx.blocking_send(Err(e.into())).ok();
                        return;
                    }
                };
            drain_stream_into_channel(dengjen_stream, tx, |wav| grpc::SynthesisChunk {
                audio_bytes: wav.as_wave_bytes(),
                real_time_factor: wav.real_time_factor().unwrap_or_default(),
            });
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }

    type SynthesizeUtteranceRealtimeStream =
        ReceiverStream<Result<grpc::RealtimeAudioChunk, Status>>;
    async fn recognize(
        &self,
        request: Request<grpc::RecognizeRequest>,
    ) -> Result<Response<grpc::RecognizeResponse>, Status> {
        let req = request.into_inner();
        let transcriber = self.transcriber()?;
        let sample_rate = i32::try_from(req.sample_rate).map_err(|_| {
            DengjenGrpcError::InvalidArgument("Sample rate is out of range".to_string())
        })?;
        let permit = self.acquire_recognition_permit()?;
        let text = run_blocking(move || {
            let _permit = permit;
            let samples = pcm_s16le_to_f32(&req.pcm_s16le)?;
            transcriber
                .transcribe(&samples, sample_rate)
                .map_err(DengjenGrpcError::from)
        })
        .await?;
        Ok(Response::new(grpc::RecognizeResponse { text }))
    }

    async fn fetch_catalogue(
        &self,
        _request: Request<grpc::Empty>,
    ) -> Result<Response<grpc::CatalogueInfo>, Status> {
        let count = voices::fetch_catalogue(self.voice_store()?).await?;
        Ok(Response::new(grpc::CatalogueInfo {
            voice_count: u32::try_from(count).unwrap_or(u32::MAX),
        }))
    }

    async fn list_voices(
        &self,
        request: Request<grpc::ListVoicesRequest>,
    ) -> Result<Response<grpc::VoiceList>, Status> {
        let language = request
            .into_inner()
            .language
            .filter(|language| !language.trim().is_empty());
        let found = voices::list_voices(self.voice_store()?, language).await?;
        Ok(Response::new(grpc::VoiceList {
            voices: found.into_iter().map(catalogue_voice).collect(),
        }))
    }

    async fn list_installed_voices(
        &self,
        _request: Request<grpc::Empty>,
    ) -> Result<Response<grpc::InstalledVoiceList>, Status> {
        let store = self.voice_store()?;
        let inventory = voices::inventory(store).await?;
        Ok(Response::new(grpc::InstalledVoiceList {
            voices: inventory
                .installed
                .into_iter()
                .map(installed_voice_info)
                .collect(),
            damaged: inventory.damaged,
        }))
    }

    type InstallVoiceStream =
        Pin<Box<dyn Stream<Item = Result<grpc::InstallProgress, Status>> + Send>>;
    async fn install_voice(
        &self,
        request: Request<grpc::InstallVoiceRequest>,
    ) -> Result<Response<Self::InstallVoiceStream>, Status> {
        let store = self.voice_store()?;
        let permit = self.acquire_install_permit()?;
        let max_bytes = self.1.limits.max_voice_bytes;
        let progress = voices::install_voice(store, request.into_inner().key, permit, max_bytes)
            .map(|update| {
                update.map(|progress| grpc::InstallProgress {
                    done_bytes: progress.done,
                    total_bytes: progress.total,
                })
            });
        Ok(Response::new(Box::pin(progress)))
    }

    async fn remove_voice(
        &self,
        request: Request<grpc::RemoveVoiceRequest>,
    ) -> Result<Response<grpc::Empty>, Status> {
        voices::remove_voice(self.voice_store()?, request.into_inner().key).await?;
        Ok(Response::new(grpc::Empty {}))
    }

    async fn synthesize_utterance_realtime(
        &self,
        request: Request<grpc::SynthesisRequest>,
    ) -> Result<Response<Self::SynthesizeUtteranceRealtimeStream>, Status> {
        let req = request.into_inner();
        let output_config =
            output_config_from_prosody(req.prosody).map_err(Status::invalid_argument)?;
        self.check_text_size(&req.text)?;
        let synth = self.lookup_synth(&req.voice_key)?;
        let permit = self.acquire_synthesis_permit()?;

        let (tx, rx) = mpsc::channel(512);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let realtime_speech_stream = match synth.synthesize_streamed(
                req.text,
                output_config,
                55,
                3,
                CancellationToken::new(),
            ) {
                Ok(stream) => stream,
                Err(e) => {
                    tx.blocking_send(Err(DengjenGrpcError::from(e).into())).ok();
                    return;
                }
            };
            drain_stream_into_channel(realtime_speech_stream, tx, |wav| grpc::RealtimeAudioChunk {
                audio_bytes: wav.as_wave_bytes(),
            });
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    setup_logging()?;

    if let Err(error) = init_ort_environment() {
        log::error!("Could not initialize onnxruntime environment: {error}");
    }

    let transcriber =
        recognition::load_transcriber(recognition::stt_config_from_lookup(|name| {
            std::env::var(name).ok()
        })?)?;

    let voice_store = voices::open_store(voices::voices_config_from_lookup(|name| {
        std::env::var(name).ok()
    })?)?;

    let authenticator = Authenticator::from_env()?;
    log_authentication_mode(&authenticator);

    let voice_roots = VoiceRoots::from_env()?;
    log::info!("LoadVoice accepts: {}", voice_roots.describe());

    let addr = SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
        resolve_listen_port(),
    );
    let listener = TcpListener::bind(addr).await?;
    let bound_port = listener.local_addr()?.port();
    println!("{}", listening_announcement(bound_port));
    std::io::stdout().flush()?;
    log::info!("Dengjen GRPC server listening on 127.0.0.1:{bound_port}");

    let limits = Limits::from_env();
    log::info!("Dengjen GRPC limits: {limits:?}");
    let service = DengjenGrpcService::with_limits(limits)
        .with_transcriber(transcriber)
        .with_voice_store(voice_store)
        .with_voice_roots(voice_roots);
    let server = DengjenGrpcServer::new(service)
        .max_decoding_message_size(limits.max_message_bytes)
        .max_encoding_message_size(limits.max_message_bytes);
    let server = with_authentication(server, authenticator);
    Server::builder()
        .add_service(server)
        .serve_with_incoming(TcpListenerStream::new(listener))
        .await?;

    Ok(())
}

#[cfg(test)]
mod error_mapping_tests;

#[cfg(test)]
mod authentication_tests;

#[cfg(test)]
mod listening_announcement_tests;

#[cfg(test)]
mod synthesis_request_proto_tests;

#[cfg(test)]
mod voice_loading_tests;

#[cfg(test)]
mod load_voice_dispatch_tests;

#[cfg(test)]
mod synth_options_tests;

#[cfg(test)]
mod recognize_rpc_tests;

#[cfg(test)]
mod voice_manager_rpc_tests;
