//! `SynthesizeUtterance` and `SynthesizeUtteranceRealtime`: request validation before a slot is
//! taken, then audio streamed from a blocking task.

use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::service::DengjenGrpcService;
use dengjen_tts::{default_batch_size, AudioOutputConfig, DengjenSpeechSynthesizer};
use dengjen_tts_core::{CancellationToken, DengjenAudioResult, DengjenError, DengjenResult};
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
        text: String,
        output: Option<AudioOutputConfig>,
    ) -> DengjenResult<Box<dyn Iterator<Item = DengjenAudioResult>>> {
        Ok(match self {
            Self::Lazy => Box::new(synth.synthesize_lazy(text, output)?),
            Self::Parallel => Box::new(synth.synthesize_parallel(text, output)?),
            Self::Batched(size) => Box::new(synth.synthesize_batched(text, output, size)?),
        })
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
        let plan = Plan::of(request.synthesis_mode, request.batch_size)?;
        let (synth, permit) = self.admit(&request.text, &request.voice_key)?;
        Ok(stream_audio(
            permit,
            move || plan.start(&synth, request.text, output),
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
        let (synth, permit) = self.admit(&request.text, &request.voice_key)?;
        Ok(stream_audio(
            permit,
            move || {
                synth.synthesize_streamed(
                    request.text,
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

    /// Checks the text size and the voice, then takes a synthesis slot.
    fn admit(
        &self,
        text: &str,
        voice_key: &str,
    ) -> GrpcResult<(
        std::sync::Arc<DengjenSpeechSynthesizer>,
        OwnedSemaphorePermit,
    )> {
        self.admission.check_text(text)?;
        let synth = self.voice(voice_key)?;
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
