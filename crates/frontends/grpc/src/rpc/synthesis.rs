//! `SynthesizeUtterance` and `SynthesizeUtteranceRealtime`: request validation before a slot is
//! taken, then audio streamed from a blocking task.

use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::service::DengjenGrpcService;
use dengjen_tts::{default_batch_size, AudioOutputConfig, DengjenSpeechSynthesizer};
use dengjen_tts_core::{
    CancellationToken, DengjenAudioResult, DengjenError, DengjenModel, DengjenResult,
};
use std::num::NonZeroUsize;
use tokio::sync::{mpsc, OwnedSemaphorePermit};
use tokio_stream::wrappers::ReceiverStream;
use tonic::Status;

const STREAM_BUFFER: usize = 512;
/// Realtime chunking is fixed; clients cannot change it.
const REALTIME_CHUNK_SIZE: usize = 55;
const REALTIME_CHUNK_PADDING: usize = 3;

pub(crate) type AudioStream<M> = ReceiverStream<Result<M, Status>>;

/// How `SynthesizeUtterance` splits the work. An unspecified mode is lazy.
#[derive(Clone, Copy)]
enum Plan {
    Lazy,
    Parallel,
    Batched(NonZeroUsize),
}

impl Plan {
    /// `batch_size` is read only for the batched mode.
    fn of(mode: i32, batch_size: Option<u32>) -> Result<Self, Status> {
        let mode = grpc::SynthesisMode::try_from(mode).map_err(|_| {
            Status::invalid_argument(format!("Unrecognized synthesis_mode value: {mode}"))
        })?;
        Ok(match mode {
            grpc::SynthesisMode::ModeUnspecified | grpc::SynthesisMode::ModeLazy => Self::Lazy,
            grpc::SynthesisMode::ModeParallel => Self::Parallel,
            grpc::SynthesisMode::ModeBatched => Self::Batched(batch_size_of(batch_size)?),
        })
    }

    fn start(
        self,
        synth: &DengjenSpeechSynthesizer,
        input: Input,
        output: Option<AudioOutputConfig>,
    ) -> DengjenResult<Box<dyn Iterator<Item = DengjenAudioResult>>> {
        let text = match input {
            Input::Text(text) => text,
            Input::Phonemes(phonemes) => {
                return Ok(Box::new(synth.synthesize_phonemes(phonemes, output)?))
            }
        };
        Ok(match self {
            Self::Lazy => Box::new(synth.synthesize_lazy(text, output)?),
            Self::Parallel => Box::new(synth.synthesize_parallel(text, output)?),
            Self::Batched(size) => Box::new(synth.synthesize_batched(text, output, size)?),
        })
    }
}

/// What a request asks to speak.
enum Input {
    Text(String),
    Phonemes(String),
}

impl Input {
    /// Exactly one of a non-empty `text` and `phonemes` must be given.
    fn of(text: String, phonemes: Option<String>) -> GrpcResult<Self> {
        let refuse = |message: &str| Err(GrpcError::InvalidArgument(message.to_owned()));
        match phonemes {
            Some(_) if !text.is_empty() => refuse("Set either `text` or `phonemes`, not both"),
            Some(phonemes) if !phonemes.trim().is_empty() => Ok(Self::Phonemes(phonemes)),
            None if !text.is_empty() => Ok(Self::Text(text)),
            _ => refuse("Set `text` or `phonemes`"),
        }
    }

    fn as_str(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Phonemes(phonemes) => phonemes,
        }
    }
}

fn check_phonemes(synth: &DengjenSpeechSynthesizer, phonemes: &str) -> GrpcResult<()> {
    match synth.unknown_phoneme(phonemes)? {
        None => Ok(()),
        Some(symbol) => Err(GrpcError::InvalidArgument(format!(
            "The voice has no phoneme `{symbol}` (U+{:04X})",
            u32::from(symbol)
        ))),
    }
}

fn batch_size_of(batch_size: Option<u32>) -> GrpcResult<NonZeroUsize> {
    match batch_size {
        None => Ok(default_batch_size()),
        Some(size) => usize::try_from(size)
            .ok()
            .and_then(NonZeroUsize::new)
            .ok_or_else(|| {
                DengjenError::InvalidConfiguration(
                    "batch_size must be greater than zero".to_owned(),
                )
                .into()
            }),
    }
}

/// Rate, volume and pitch must each be 0-100. No prosody means the voice's own output settings.
fn output_config(
    prosody: Option<grpc::ProsodyControls>,
) -> Result<Option<AudioOutputConfig>, Status> {
    prosody
        .map(|prosody| {
            Ok::<_, String>(AudioOutputConfig {
                rate: percent("rate", prosody.rate)?,
                volume: percent("volume", prosody.volume)?,
                pitch: percent("pitch", prosody.pitch)?,
                appended_silence_ms: prosody.appended_silence_ms,
            })
        })
        .transpose()
        .map_err(Status::invalid_argument)
}

fn percent(name: &str, value: Option<u32>) -> Result<Option<u8>, String> {
    value
        .map(|value| {
            u8::try_from(value)
                .ok()
                .filter(|&narrowed| narrowed <= 100)
                .ok_or_else(|| format!("`{name}` must be in the range 0-100, got {value}"))
        })
        .transpose()
}

impl DengjenGrpcService {
    pub(crate) fn synthesize(
        &self,
        request: grpc::SynthesisRequest,
    ) -> Result<AudioStream<grpc::SynthesisChunk>, Status> {
        let output = output_config(request.prosody)?;
        let input = Input::of(request.text, request.phonemes)?;
        let plan = match input {
            Input::Text(_) => Plan::of(request.synthesis_mode, request.batch_size)?,
            Input::Phonemes(_) => Plan::Lazy,
        };
        let (synth, permit) = self.admit(&input, &request.voice_key)?;
        Ok(stream_audio(
            permit,
            move || plan.start(&synth, input, output),
            |audio| grpc::SynthesisChunk {
                audio_bytes: audio.as_wave_bytes(),
                real_time_factor: audio.real_time_factor().unwrap_or_default(),
            },
        ))
    }

    pub(crate) fn synthesize_realtime(
        &self,
        request: grpc::SynthesisRequest,
    ) -> Result<AudioStream<grpc::RealtimeAudioChunk>, Status> {
        let output = output_config(request.prosody)?;
        let input = Input::of(request.text, request.phonemes)?;
        let (synth, permit) = self.admit(&input, &request.voice_key)?;
        Ok(stream_audio(
            permit,
            move || {
                let start = match input {
                    Input::Text(_) => DengjenSpeechSynthesizer::synthesize_streamed,
                    Input::Phonemes(_) => DengjenSpeechSynthesizer::synthesize_phonemes_streamed,
                };
                let (Input::Text(speech) | Input::Phonemes(speech)) = input;
                start(
                    &synth,
                    speech,
                    output,
                    REALTIME_CHUNK_SIZE,
                    REALTIME_CHUNK_PADDING,
                    CancellationToken::new(),
                )
            },
            |samples| grpc::RealtimeAudioChunk {
                audio_bytes: samples.as_wave_bytes(),
            },
        ))
    }

    /// Checks the input size, the voice and any phonemes, then takes a synthesis slot.
    fn admit(
        &self,
        input: &Input,
        voice_key: &str,
    ) -> GrpcResult<(
        std::sync::Arc<DengjenSpeechSynthesizer>,
        OwnedSemaphorePermit,
    )> {
        self.admission.check_text(input.as_str())?;
        let synth = self.voice(voice_key)?;
        if let Input::Phonemes(phonemes) = input {
            check_phonemes(&synth, phonemes)?;
        }
        Ok((synth, self.admission.synthesis_permit()?))
    }
}

/// Runs `start` and sends each chunk on a blocking task that holds `permit`. The first error is
/// the last item; a client that leaves stops the task at the next chunk.
fn stream_audio<C, M, I>(
    permit: OwnedSemaphorePermit,
    start: impl FnOnce() -> DengjenResult<I> + Send + 'static,
    to_message: impl Fn(C) -> M + Send + 'static,
) -> AudioStream<M>
where
    I: Iterator<Item = DengjenResult<C>>,
    M: Send + 'static,
{
    let (sender, receiver) = mpsc::channel(STREAM_BUFFER);
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let chunks = start().map_err(GrpcError::from);
        send_chunks(chunks, &sender, to_message);
    });
    ReceiverStream::new(receiver)
}

fn send_chunks<C, M>(
    chunks: GrpcResult<impl Iterator<Item = DengjenResult<C>>>,
    sender: &mpsc::Sender<Result<M, Status>>,
    to_message: impl Fn(C) -> M,
) {
    let chunks = match chunks {
        Ok(chunks) => chunks,
        Err(error) => {
            // A client that already left needs no error.
            let _ = sender.blocking_send(Err(error.into()));
            return;
        }
    };
    for chunk in chunks {
        let item = chunk
            .map(&to_message)
            .map_err(|error| Status::from(GrpcError::from(error)));
        let failed = item.is_err();
        if sender.blocking_send(item).is_err() || failed {
            return;
        }
    }
}
