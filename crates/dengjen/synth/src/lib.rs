#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use flume::{Receiver, SendError, Sender};
use rayon::{prelude::*, ThreadPool, ThreadPoolBuilder};

mod model_type;
mod utils;
pub use dengjen_tts_core::*;
pub use model_type::{load_voice_with, read_model_type, ModelType};

pub fn detect_model_type(config_path: &Path) -> DengjenResult<String> {
    let raw = std::fs::read_to_string(config_path).map_err(|why| {
        DengjenError::FailedToLoadResource(format!(
            "Failed to read model config: `{}`. Caused by: `{}`",
            config_path.display(),
            why
        ))
    })?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|why| {
        DengjenError::FailedToLoadResource(format!(
            "Failed to parse model config from file: `{}`. Caused by: `{}`",
            config_path.display(),
            why
        ))
    })?;
    let model_type = parsed
        .get("model_type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("piper");
    Ok(model_type.to_owned())
}

struct ParamRange {
    min: f32,
    max: f32,
}

const SPEED_PARAM_RANGE: ParamRange = ParamRange { min: 0.5, max: 5.5 };
const VOLUME_PARAM_RANGE: ParamRange = ParamRange { min: 0.0, max: 1.0 };
const PITCH_PARAM_RANGE: ParamRange = ParamRange { min: 0.5, max: 1.5 };

/// Amplitude, as a fraction of full scale, below which a vocoder's trailing
/// output is treated as the model's own baked-in silence rather than speech.
const TRAILING_SILENCE_THRESHOLD: f32 = 0.015;
const TAIL_FADE_MS: usize = 5;

static SYNTHESIS_THREAD_POOL: OnceLock<Result<ThreadPool, String>> = OnceLock::new();

/// Returns the shared synthesis thread pool, building it on first use.
///
/// A job on this pool must not consume a [`RealtimeSpeechStream`]: the stream's producer runs
/// here too, so enough blocked consumers deadlock the pool.
///
/// A construction failure (for example an OS thread limit) is reported as an
/// error on every call instead of panicking.
pub fn synthesis_thread_pool() -> DengjenResult<&'static ThreadPool> {
    SYNTHESIS_THREAD_POOL
        .get_or_init(|| {
            let core_count = std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(4);
            ThreadPoolBuilder::new()
                .num_threads(core_count * 4)
                .thread_name(|index| format!("dengjen_synth_{index}"))
                .build()
                .map_err(|why| format!("Failed to build the synthesis thread pool: {why}"))
        })
        .as_ref()
        .map_err(|message| DengjenError::OperationError(message.clone()))
}

/// Resolves an unset `batch_size` to a sane default. Capped well below the
/// core count because `Mutex<Session>` already serializes the actual
/// inference call regardless of how many callers are ready to make it —
/// spawning more than a handful of queued callers buys nothing.
pub fn default_batch_size() -> NonZeroUsize {
    const MAX_DEFAULT_BATCH_SIZE: NonZeroUsize = NonZeroUsize::new(4).unwrap();
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    cores.min(MAX_DEFAULT_BATCH_SIZE)
}

/// Upper bound for `appended_silence_ms`, rejected with
/// [`DengjenError::InvalidConfiguration`] above it.
pub const MAX_APPENDED_SILENCE_MS: u32 = 60_000;
const MAX_SILENCE_SAMPLES: usize = 64 * 1024 * 1024;

/// Adapter between `AudioOutputConfig` and the audio-ops sonic port.
struct SonicStream(dengjen_audio_ops::SonicStream);

impl SonicStream {
    fn new(sample_rate: i32, channels: i32) -> DengjenResult<Self> {
        let invalid = |what: &str| {
            DengjenError::OperationError(format!("Sonic Error: {what} is out of range"))
        };
        let rate = u32::try_from(sample_rate).map_err(|_| invalid("sample rate"))?;
        let channels = u32::try_from(channels).map_err(|_| invalid("channel count"))?;
        dengjen_audio_ops::SonicStream::new(rate, channels)
            .map(Self)
            .map_err(|err| DengjenError::OperationError(format!("Sonic Error: {err}")))
    }

    fn set_speed(&mut self, speed: f32) {
        self.0.set_speed(speed);
    }

    fn set_volume(&mut self, volume: f32) {
        self.0.set_volume(volume);
    }

    fn set_pitch(&mut self, pitch: f32) {
        self.0.set_pitch(pitch);
    }

    fn write(&mut self, input: &[f32]) {
        self.0.write_f32(input);
    }

    fn flush(&mut self) {
        self.0.flush();
    }

    fn samples_available(&self) -> usize {
        self.0.available_frames()
    }

    fn read(&mut self, max_frames: usize) -> Vec<f32> {
        self.0.read_f32(max_frames)
    }
}

#[derive(Clone)]
pub struct AudioOutputConfig {
    pub rate: Option<u8>,
    pub volume: Option<u8>,
    pub pitch: Option<u8>,
    pub appended_silence_ms: Option<u32>,
}

impl AudioOutputConfig {
    fn apply(&self, mut audio: Audio) -> DengjenAudioResult {
        let samples = audio.samples.take();
        let processed = self.apply_to_raw_samples(
            samples.into(),
            audio.info.sample_rate,
            audio.info.num_channels,
        )?;
        audio.samples.merge(processed);
        if let Some(silence_ms) = self.appended_silence_ms {
            let silence = self.generate_silence(
                silence_ms as usize,
                audio.info.sample_rate,
                audio.info.num_channels,
            )?;
            audio.samples.merge(silence);
        }
        Ok(audio)
    }

    fn apply_to_raw_samples(
        &self,
        samples: AudioSamples,
        sample_rate: usize,
        num_channels: usize,
    ) -> DengjenResult<AudioSamples> {
        if samples.is_empty() {
            return Ok(samples);
        }
        let input = samples.into_vec();
        Self::sonic_stream_dimensions(input.len(), sample_rate, num_channels)?;
        let mut stream = self.sonic_stream(sample_rate, num_channels)?;

        stream.write(&input);
        stream.flush();

        let available_frames = stream.samples_available();
        if available_frames == 0 {
            return Err(sonic_produced_no_audio());
        }

        let mut output = stream.read(available_frames);
        if self.volume == Some(0) {
            output.fill(0.0);
        }
        Ok(output.into())
    }

    /// A sonic stream set up with this config's rate, volume and pitch.
    fn sonic_stream(&self, sample_rate: usize, num_channels: usize) -> DengjenResult<SonicStream> {
        let (rate, channels, _) = Self::sonic_stream_dimensions(0, sample_rate, num_channels)?;
        let mut stream = SonicStream::new(rate, channels)?;
        if let Some(pct) = self.rate {
            let speed = utils::percent_to_param(pct, SPEED_PARAM_RANGE.min, SPEED_PARAM_RANGE.max);
            stream.set_speed(speed);
        }
        if let Some(pct) = self.volume.filter(|&pct| pct != 0) {
            let volume =
                utils::percent_to_param(pct, VOLUME_PARAM_RANGE.min, VOLUME_PARAM_RANGE.max);
            stream.set_volume(volume);
        }
        if let Some(pct) = self.pitch {
            let pitch = utils::percent_to_param(pct, PITCH_PARAM_RANGE.min, PITCH_PARAM_RANGE.max);
            stream.set_pitch(pitch);
        }
        Ok(stream)
    }

    fn sonic_stream_dimensions(
        sample_len: usize,
        sample_rate: usize,
        num_channels: usize,
    ) -> DengjenResult<(i32, i32, i32)> {
        let invalid = |what: &str| {
            DengjenError::OperationError(format!("Sonic Error: {what} is out of range"))
        };
        if num_channels == 0 {
            return Err(DengjenError::OperationError(
                "Sonic Error: audio has zero channels".to_string(),
            ));
        }
        let rate = i32::try_from(sample_rate).map_err(|_| invalid("sample rate"))?;
        let channels = i32::try_from(num_channels).map_err(|_| invalid("channel count"))?;
        let frames =
            i32::try_from(sample_len / num_channels).map_err(|_| invalid("frame count"))?;
        Ok((rate, channels, frames))
    }

    fn generate_silence(
        &self,
        time_ms: usize,
        sample_rate: usize,
        num_channels: usize,
    ) -> DengjenResult<AudioSamples> {
        if time_ms > MAX_APPENDED_SILENCE_MS as usize {
            return Err(DengjenError::InvalidConfiguration(format!(
                "appended_silence_ms {time_ms} exceeds the maximum of {MAX_APPENDED_SILENCE_MS}"
            )));
        }
        let sample_count = time_ms
            .checked_mul(sample_rate)
            .and_then(|n| n.checked_mul(num_channels))
            .map(|n| n / 1000)
            .filter(|&n| n <= MAX_SILENCE_SAMPLES)
            .ok_or_else(|| {
                DengjenError::InvalidConfiguration(
                    "appended silence exceeds the maximum sample budget".to_string(),
                )
            })?;
        let silence = vec![0f32; sample_count];
        self.apply_to_raw_samples(silence.into(), sample_rate, num_channels)
    }
}

/// Sonic returned no audio at all for a non-empty input. In practice this happens when the input is
/// only a sample or two long and the rate speeds it up.
fn sonic_produced_no_audio() -> DengjenError {
    DengjenError::OperationError(
        "Sonic Error: failed to apply audio config. Invalid parameter value for rate, volume, or pitch".to_string(),
    )
}

/// Applies an [`AudioOutputConfig`] to one sentence whose audio arrives in chunks.
///
/// Sonic's time-stretching works on pitch periods and keeps state between writes. Running each
/// chunk through its own freshly created and flushed stream resets that state at every chunk
/// seam and pads every chunk's end, which is audible whenever the rate or pitch is not 1x. One
/// stream per sentence, flushed once at the end, gives the same audio as shaping the whole
/// sentence at once.
struct StreamShaper {
    stream: SonicStream,
    mute: bool,
    wrote_input: bool,
    produced_output: bool,
}

impl StreamShaper {
    fn new(
        config: &AudioOutputConfig,
        sample_rate: usize,
        num_channels: usize,
    ) -> DengjenResult<Self> {
        Ok(Self {
            stream: config.sonic_stream(sample_rate, num_channels)?,
            mute: config.volume == Some(0),
            wrote_input: false,
            produced_output: false,
        })
    }

    /// Feeds one chunk and returns whatever shaped audio is ready (possibly none yet).
    fn push(&mut self, samples: &AudioSamples) -> AudioSamples {
        self.wrote_input |= !samples.is_empty();
        self.stream.write(samples.as_slice());
        self.take_available()
    }

    /// Flushes the stream at the end of the sentence and returns the remaining audio. Fails like
    /// [`AudioOutputConfig::apply_to_raw_samples`] when the sentence had audio but sonic returned
    /// none of it.
    fn finish(mut self) -> DengjenResult<AudioSamples> {
        self.stream.flush();
        let tail = self.take_available();
        if self.wrote_input && !self.produced_output {
            return Err(sonic_produced_no_audio());
        }
        Ok(tail)
    }

    /// Reads all audio sonic has ready, muted if the volume is 0.
    fn take_available(&mut self) -> AudioSamples {
        let mut output = self.stream.read(self.stream.samples_available());
        self.produced_output |= !output.is_empty();
        if self.mute {
            output.fill(0.0);
        }
        output.into()
    }
}

#[non_exhaustive]
pub enum StreamMode {
    Lazy,
    Parallel,
    Realtime {
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    },
    Batched {
        batch_size: NonZeroUsize,
    },
}

#[non_exhaustive]
pub enum AudioChunkStream {
    Lazy(DengjenSpeechStreamLazy),
    Parallel(DengjenSpeechStreamParallel),
    Realtime(RealtimeSpeechStream),
    Batched(DengjenSpeechStreamBatched),
}

impl Iterator for AudioChunkStream {
    type Item = DengjenResult<AudioSamples>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Lazy(stream) => stream.next().map(|res| res.map(|audio| audio.samples)),
            Self::Parallel(stream) => stream.next().map(|res| res.map(|audio| audio.samples)),
            Self::Batched(stream) => stream.next().map(|res| res.map(|audio| audio.samples)),
            Self::Realtime(stream) => stream.next(),
        }
    }
}

pub struct DengjenSpeechSynthesizer {
    backend: Arc<dyn DengjenModel + Sync + Send>,
}

impl DengjenSpeechSynthesizer {
    pub fn new(model: Arc<dyn DengjenModel + Sync + Send>) -> DengjenResult<Self> {
        Ok(Self { backend: model })
    }

    /// Stops the model's inference running on another thread now; see
    /// [`DengjenModel::interrupt`].
    pub fn interrupt(&self) -> bool {
        self.backend.interrupt()
    }

    #[inline(always)]
    pub fn clone_model(&self) -> Arc<dyn DengjenModel + Send + Sync> {
        Arc::clone(&self.backend)
    }

    fn task_provider(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> SpeechSynthesisTaskProvider {
        SpeechSynthesisTaskProvider {
            model: self.clone_model(),
            text,
            output_config,
        }
    }

    pub fn synthesize_lazy(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<DengjenSpeechStreamLazy> {
        DengjenSpeechStreamLazy::new(self.task_provider(text, output_config))
    }

    pub fn synthesize_parallel(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<DengjenSpeechStreamParallel> {
        DengjenSpeechStreamParallel::new(self.task_provider(text, output_config))
    }

    pub fn synthesize_batched(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
        batch_size: NonZeroUsize,
    ) -> DengjenResult<DengjenSpeechStreamBatched> {
        DengjenSpeechStreamBatched::new(self.task_provider(text, output_config), batch_size)
    }

    pub fn synthesize_streamed(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<RealtimeSpeechStream> {
        let info = self.backend.audio_output_info()?;
        RealtimeSpeechStream::new(
            self.task_provider(text, output_config),
            chunk_size,
            chunk_padding,
            info.sample_rate,
            info.num_channels,
            cancel_token,
        )
    }

    pub fn synthesize_samples(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
        mode: StreamMode,
    ) -> DengjenResult<AudioChunkStream> {
        match mode {
            StreamMode::Lazy => Ok(AudioChunkStream::Lazy(
                self.synthesize_lazy(text, output_config)?,
            )),
            StreamMode::Parallel => Ok(AudioChunkStream::Parallel(
                self.synthesize_parallel(text, output_config)?,
            )),
            StreamMode::Batched { batch_size } => Ok(AudioChunkStream::Batched(
                self.synthesize_batched(text, output_config, batch_size)?,
            )),
            StreamMode::Realtime {
                chunk_size,
                chunk_padding,
                cancel_token,
            } => Ok(AudioChunkStream::Realtime(self.synthesize_streamed(
                text,
                output_config,
                chunk_size,
                chunk_padding,
                cancel_token,
            )?)),
        }
    }

    pub fn synthesize_to_file(
        &self,
        filename: &Path,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<()> {
        let mut collected: Vec<f32> = Vec::new();
        for chunk in self.synthesize_parallel(text, output_config)? {
            collected.extend(chunk?.into_vec());
        }
        if collected.is_empty() {
            return Err(DengjenError::OperationError(
                "No speech data to write".to_string(),
            ));
        }

        let info = self.backend.audio_output_info()?;
        let to_u32 = |value: usize, what: &str| {
            u32::try_from(value).map_err(|_| {
                DengjenError::OperationError(format!("{what} {value} is out of range"))
            })
        };
        let samples = AudioSamples::from(collected);
        dengjen_audio_ops::write_wave_samples_to_file(
            filename,
            samples.to_i16_vec().iter(),
            to_u32(info.sample_rate, "sample rate")?,
            to_u32(info.num_channels, "channel count")?,
            to_u32(info.sample_width, "sample width")?,
        )?;
        Ok(())
    }
}

impl DengjenModel for DengjenSpeechSynthesizer {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        self.backend.audio_output_info()
    }
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        self.backend.phonemize_text(text)
    }
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        self.backend.speak_batch(phoneme_batches)
    }
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.backend.speak_one_sentence(phonemes)
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        self.backend.get_default_synthesis_config()
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        self.backend.get_fallback_synthesis_config()
    }
    fn set_fallback_synthesis_config(
        &self,
        synthesis_config: &SynthesisConfig,
    ) -> DengjenResult<()> {
        self.backend.set_fallback_synthesis_config(synthesis_config)
    }
    fn get_language(&self) -> DengjenResult<Option<String>> {
        self.backend.get_language()
    }
    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        self.backend.get_speakers()
    }
    fn properties(&self) -> DengjenResult<HashMap<String, String>> {
        self.backend.properties()
    }
    fn supports_streaming_output(&self) -> bool {
        self.backend.supports_streaming_output()
    }
    fn stream_synthesis<'a>(
        &'a self,
        phonemes: String,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<Box<dyn Iterator<Item = DengjenResult<AudioSamples>> + Send + Sync + 'a>>
    {
        self.backend
            .stream_synthesis(phonemes, chunk_size, chunk_padding, cancel_token)
    }
}

/// Groups everything a stream constructor needs to turn input text into
/// audio — the model to synthesize with, the text itself, and the optional
/// post-processing config — so callers pass one value instead of three.
struct SpeechSynthesisTaskProvider {
    model: Arc<dyn DengjenModel + Sync + Send>,
    text: String,
    output_config: Option<AudioOutputConfig>,
}

impl SpeechSynthesisTaskProvider {
    fn get_phonemes(&self) -> DengjenResult<Vec<String>> {
        Ok(self.model.phonemize_text(&self.text)?.to_vec())
    }

    fn shape_output(&self, mut audio: Audio) -> DengjenAudioResult {
        let num_channels = audio.info.num_channels;
        audio
            .samples
            .trim_trailing_silence(TRAILING_SILENCE_THRESHOLD, num_channels);
        audio
            .samples
            .fade_out(audio.info.sample_rate * TAIL_FADE_MS / 1000 * num_channels);
        match &self.output_config {
            Some(config) => config.apply(audio),
            None => Ok(audio),
        }
    }

    fn process_one_sentence(&self, sentence: String) -> DengjenAudioResult {
        let audio = self.model.speak_one_sentence(sentence)?;
        self.shape_output(audio)
    }

    #[allow(dead_code)]
    fn process_batches(&self, sentences: Vec<String>) -> DengjenResult<Vec<Audio>> {
        self.model
            .speak_batch(sentences)?
            .into_iter()
            .map(|audio| self.shape_output(audio))
            .collect()
    }
}

/// Pulls one sentence's audio out of the underlying model on each
/// `Iterator::next` call, rather than synthesizing everything up front.
pub struct DengjenSpeechStreamLazy {
    provider: SpeechSynthesisTaskProvider,
    pending_sentences: std::vec::IntoIter<String>,
    next_chunk_index: usize,
    span: tracing::Span,
}

impl DengjenSpeechStreamLazy {
    fn new(provider: SpeechSynthesisTaskProvider) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "lazy");
        let pending_sentences = span.in_scope(|| provider.get_phonemes())?.into_iter();
        Ok(Self {
            provider,
            pending_sentences,
            next_chunk_index: 0,
            span,
        })
    }
}

impl Iterator for DengjenSpeechStreamLazy {
    type Item = DengjenAudioResult;

    fn next(&mut self) -> Option<Self::Item> {
        let sentence = self.pending_sentences.next()?;
        let chunk_index = self.next_chunk_index;
        self.next_chunk_index += 1;
        let provider = &self.provider;
        Some(self.span.in_scope(|| {
            let chunk_span = tracing::debug_span!("chunk", chunk_index);
            let _enter = chunk_span.enter();
            let result = provider.process_one_sentence(sentence);
            if let Ok(audio) = &result {
                tracing::debug!(sample_count = audio.len(), "chunk_ready");
            }
            result
        }))
    }
}

#[must_use]
pub struct DengjenSpeechStreamParallel {
    finished: std::vec::IntoIter<DengjenAudioResult>,
    // Kept only to hold the span open for the stream's lifetime; `new()` already
    // performs all synthesis eagerly, so no code path reads it back.
    _span: tracing::Span,
}

impl DengjenSpeechStreamParallel {
    fn new(provider: SpeechSynthesisTaskProvider) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "parallel");
        let sentences = span.in_scope(|| provider.get_phonemes())?;
        let worker_span = span.clone();
        let finished: Vec<DengjenAudioResult> = synthesis_thread_pool()?.install(|| {
            sentences
                .into_par_iter()
                .enumerate()
                .map(|(chunk_index, sentence)| {
                    worker_span.in_scope(|| {
                        let chunk_span = tracing::debug_span!("chunk", chunk_index);
                        let _enter = chunk_span.enter();
                        let result = provider.process_one_sentence(sentence);
                        if let Ok(audio) = &result {
                            tracing::debug!(sample_count = audio.len(), "chunk_ready");
                        }
                        result
                    })
                })
                .collect()
        });
        Ok(Self {
            finished: finished.into_iter(),
            _span: span,
        })
    }
}

impl Iterator for DengjenSpeechStreamParallel {
    type Item = DengjenAudioResult;

    fn next(&mut self) -> Option<Self::Item> {
        self.finished.next()
    }
}

// tracing::Span holds a Dispatch over `dyn Subscriber`, which strips the
// auto-derived UnwindSafe/RefUnwindSafe impls even though the span itself
// carries no invariant a caller could observe as broken after a panic.
impl std::panic::UnwindSafe for DengjenSpeechStreamParallel {}
impl std::panic::RefUnwindSafe for DengjenSpeechStreamParallel {}

/// Synthesizes sentences in bounded-size concurrent groups: parallel within
/// a group of `batch_size`, sequential across groups. Unlike
/// `DengjenSpeechStreamParallel`, which computes the whole request eagerly
/// in `new()`, this stream computes lazily — one group at a time, only when
/// `next()` needs more — so building it is cheap and the first group's
/// audio can stream out before later groups are even started.
pub struct DengjenSpeechStreamBatched {
    provider: SpeechSynthesisTaskProvider,
    pending: std::vec::IntoIter<String>,
    batch_size: NonZeroUsize,
    buffered: std::vec::IntoIter<DengjenAudioResult>,
    next_chunk_index: usize,
    span: tracing::Span,
}

impl DengjenSpeechStreamBatched {
    fn new(provider: SpeechSynthesisTaskProvider, batch_size: NonZeroUsize) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "batched");
        let pending = span.in_scope(|| provider.get_phonemes())?.into_iter();
        Ok(Self {
            provider,
            pending,
            batch_size,
            buffered: Vec::new().into_iter(),
            next_chunk_index: 0,
            span,
        })
    }

    fn compute_next_group(&mut self) -> Option<Vec<DengjenAudioResult>> {
        let group: Vec<String> = (&mut self.pending).take(self.batch_size.get()).collect();
        if group.is_empty() {
            return None;
        }
        let provider = &self.provider;
        let start_index = self.next_chunk_index;
        self.next_chunk_index += group.len();
        let span = &self.span;
        let pool = match synthesis_thread_pool() {
            Ok(pool) => pool,
            Err(error) => {
                self.pending = Vec::new().into_iter();
                return Some(vec![Err(error)]);
            }
        };
        Some(pool.install(|| {
            span.in_scope(|| {
                group
                    .into_par_iter()
                    .enumerate()
                    .map(|(offset, sentence)| {
                        let chunk_index = start_index + offset;
                        let chunk_span = tracing::debug_span!("chunk", chunk_index);
                        let _enter = chunk_span.enter();
                        let result = provider.process_one_sentence(sentence);
                        if let Ok(audio) = &result {
                            tracing::debug!(sample_count = audio.len(), "chunk_ready");
                        }
                        result
                    })
                    .collect()
            })
        }))
    }
}

impl Iterator for DengjenSpeechStreamBatched {
    type Item = DengjenAudioResult;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(result) = self.buffered.next() {
            return Some(result);
        }
        let group = self.compute_next_group()?;
        self.buffered = group.into_iter();
        self.buffered.next()
    }
}

// Same rationale as `DengjenSpeechStreamParallel`'s impls above.
impl std::panic::UnwindSafe for DengjenSpeechStreamBatched {}
impl std::panic::RefUnwindSafe for DengjenSpeechStreamBatched {}

const MAX_STREAM_CHUNK_SIZE: usize = 1_000_000;

pub struct RealtimeSpeechStream {
    rx: Receiver<DengjenResult<AudioSamples>>,
    cancel_token: CancellationToken,
    span: tracing::Span,
    next_chunk_index: usize,
}

impl RealtimeSpeechStream {
    fn next_chunk_size(base_chunk_size: usize, sentences_seen: usize) -> usize {
        let extra_multiples = sentences_seen.min(4);
        let growth = base_chunk_size.saturating_mul(extra_multiples);
        base_chunk_size
            .saturating_add(growth)
            .min(MAX_STREAM_CHUNK_SIZE)
    }

    fn new(
        provider: SpeechSynthesisTaskProvider,
        chunk_size: usize,
        chunk_padding: usize,
        sample_rate: usize,
        num_channels: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "realtime");
        let sentences = span.in_scope(|| provider.get_phonemes())?;
        let (tx, rx) = flume::unbounded();
        let producer_cancel_token = cancel_token.clone();
        let producer_span = span.clone();

        // An unwinding job would abort the whole process, and dropping `tx` on
        // unwind would end the stream as if synthesis had succeeded.
        synthesis_thread_pool()?.spawn(move || {
            let _enter = producer_span.enter();
            let cancel_token = producer_cancel_token;
            let produced = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for (sentence_index, phonemes) in sentences.into_iter().enumerate() {
                    if cancel_token.is_cancelled() {
                        return;
                    }

                    let this_chunk_size = Self::next_chunk_size(chunk_size, sentence_index);
                    let stream = match provider.model.stream_synthesis(
                        phonemes,
                        this_chunk_size,
                        chunk_padding,
                        cancel_token.clone(),
                    ) {
                        Ok(stream) => stream,
                        Err(err) => {
                            let _ = tx.send(Err(err));
                            return;
                        }
                    };

                    let stream_result = Self::process_rt_stream(
                        stream,
                        &tx,
                        provider.output_config.as_ref(),
                        sample_rate,
                        num_channels,
                        &cancel_token,
                    );
                    if stream_result.is_err() {
                        return;
                    }
                }
            }));
            if let Err(payload) = produced {
                let message = panic_message(payload.as_ref());
                tracing::error!(%message, "synthesis worker panicked");
                let _ = tx.send(Err(DengjenError::InferenceError(format!(
                    "synthesis worker panicked: {message}"
                ))));
            }
        });

        Ok(Self {
            rx,
            cancel_token,
            span,
            next_chunk_index: 0,
        })
    }

    fn process_rt_stream(
        stream: AudioStreamIterator,
        tx: &Sender<DengjenResult<AudioSamples>>,
        output_config: Option<&AudioOutputConfig>,
        sample_rate: usize,
        num_channels: usize,
        cancel_token: &CancellationToken,
    ) -> Result<(), SendError<DengjenResult<AudioSamples>>> {
        let mut shaper = match output_config
            .map(|config| StreamShaper::new(config, sample_rate, num_channels))
            .transpose()
        {
            Ok(shaper) => shaper,
            Err(err) => return tx.send(Err(err)),
        };
        for chunk in stream {
            if cancel_token.is_cancelled() {
                return Ok(());
            }
            let shaped = match (chunk, shaper.as_mut()) {
                (Ok(samples), Some(shaper)) => Ok(shaper.push(&samples)),
                (Ok(samples), None) => Ok(samples),
                (Err(err), _) => Err(err),
            };
            if matches!(&shaped, Ok(samples) if samples.is_empty()) {
                continue;
            }
            tx.send(shaped)?;
        }

        if cancel_token.is_cancelled() {
            return Ok(());
        }
        if let Some(tail) = shaper.map(StreamShaper::finish) {
            if !matches!(&tail, Ok(samples) if samples.is_empty()) {
                tx.send(tail)?;
            }
        }
        let Some(config) = output_config else {
            return Ok(());
        };
        let Some(silence_ms) = config.appended_silence_ms else {
            return Ok(());
        };
        let silence = config.generate_silence(silence_ms as usize, sample_rate, num_channels);
        tx.send(silence)
    }
}

impl Iterator for RealtimeSpeechStream {
    type Item = DengjenResult<AudioSamples>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.cancel_token.is_cancelled() {
            return None;
        }
        let result = self.rx.recv().ok()?;
        let chunk_index = self.next_chunk_index;
        self.next_chunk_index += 1;
        self.span.in_scope(|| {
            let chunk_span = tracing::debug_span!("chunk", chunk_index);
            let _enter = chunk_span.enter();
            if let Ok(samples) = &result {
                tracing::debug!(sample_count = samples.len(), "chunk_ready");
            }
        });
        Some(result)
    }
}

// See the same impls on `DengjenSpeechStreamParallel` above for why this is semver-safe.
impl std::panic::UnwindSafe for RealtimeSpeechStream {}
impl std::panic::RefUnwindSafe for RealtimeSpeechStream {}

#[cfg(test)]
mod chunk_size_growth_tests;

#[cfg(test)]
mod cancellation_tests;

#[cfg(test)]
mod realtime_stream_error_tests;

#[cfg(test)]
mod audio_output_config_tests;

#[cfg(test)]
mod stream_mode_tests;

#[cfg(test)]
mod model_type_detection_tests;

#[cfg(test)]
mod default_batch_size_tests;
