//! The stream that yields audio while a sentence is still being spoken (RULE-037, RULE-175,
//! RULE-218, RULE-219).

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe, RefUnwindSafe, UnwindSafe};

use dengjen_tts_core::{
    panic_message, AudioSamples, CancellationToken, DengjenError, DengjenResult,
};
use flume::{Receiver, SendError, Sender};
use tracing::Span;

use crate::chunk_trace::trace_chunk;
use crate::output_config::AudioFormat;
use crate::pool::synthesis_thread_pool;
use crate::sentence_streams::{Input, Speaker};
use crate::shaping::{appended_silence, SentenceShaper};

const MAX_STREAM_CHUNK_SIZE: usize = 1_000_000;
const MAX_CHUNK_GROWTH: usize = 4;

type Item = DengjenResult<AudioSamples>;

/// Yields audio as soon as the model makes it, from a producer on the synthesis pool.
///
/// An error is always the last item. Once the request's token is cancelled, the stream yields
/// nothing more. A call to `next` that is already waiting returns only when the model's current
/// call returns.
pub struct RealtimeSpeechStream {
    items: Receiver<Item>,
    cancel_token: CancellationToken,
    next_index: usize,
    span: Span,
}

/// How a realtime request asks the model for chunks, and how the caller stops it.
pub(crate) struct Chunking {
    pub(crate) chunk_size: usize,
    pub(crate) chunk_padding: usize,
    pub(crate) cancel_token: CancellationToken,
}

impl RealtimeSpeechStream {
    pub(crate) fn new(
        speaker: Speaker,
        input: Input<'_>,
        chunking: Chunking,
    ) -> DengjenResult<Self> {
        let format = AudioFormat::from(&speaker.model.audio_output_info()?);
        let span = tracing::info_span!("synthesis_request", mode = "realtime");
        let sentences = span.in_scope(|| speaker.sentences(input))?;
        let (sender, items) = flume::unbounded();
        let cancel_token = chunking.cancel_token.clone();
        let producer = Producer {
            speaker,
            format,
            chunking,
            sender,
        };
        let producer_span = span.clone();
        synthesis_thread_pool()?.spawn(move || producer_span.in_scope(|| producer.run(sentences)));
        Ok(Self {
            items,
            cancel_token,
            next_index: 0,
            span,
        })
    }
}

impl Iterator for RealtimeSpeechStream {
    type Item = Item;

    fn next(&mut self) -> Option<Self::Item> {
        if self.cancel_token.is_cancelled() {
            return None;
        }
        let item = self.items.recv().ok()?;
        if self.cancel_token.is_cancelled() {
            return None;
        }
        let index = self.next_index;
        self.next_index += 1;
        Some(
            self.span
                .in_scope(|| trace_chunk(index, AudioSamples::len, || item)),
        )
    }
}

// `Span` holds a `dyn Subscriber`, which removes the automatic impls. The stream never exposes a
// value that a panic left half-changed.
impl UnwindSafe for RealtimeSpeechStream {}
impl RefUnwindSafe for RealtimeSpeechStream {}

/// Why a producer stops before the last sentence.
enum Stop {
    /// The caller cancelled the request or dropped the stream.
    Unwanted,
    Failed(DengjenError),
}

impl From<DengjenError> for Stop {
    fn from(error: DengjenError) -> Self {
        Self::Failed(error)
    }
}

impl From<SendError<Item>> for Stop {
    fn from(_: SendError<Item>) -> Self {
        Self::Unwanted
    }
}

struct Producer {
    speaker: Speaker,
    format: AudioFormat,
    chunking: Chunking,
    sender: Sender<Item>,
}

impl Producer {
    fn run(self, sentences: Vec<String>) {
        // Rayon aborts the process when a spawned job panics, so the panic is caught here.
        let error = match catch_unwind(AssertUnwindSafe(|| self.speak_all(sentences))) {
            Ok(Ok(()) | Err(Stop::Unwanted)) => return,
            Ok(Err(Stop::Failed(error))) => error,
            Err(payload) => worker_panicked(payload.as_ref()),
        };
        // Sending fails only when the caller dropped the stream.
        let _ = self.sender.send(Err(error));
    }

    fn speak_all(&self, sentences: Vec<String>) -> Result<(), Stop> {
        sentences
            .into_iter()
            .enumerate()
            .try_for_each(|(index, phonemes)| {
                self.check_wanted()?;
                self.speak(phonemes, grown_chunk_size(self.chunking.chunk_size, index))
            })
    }

    /// On an early return the shaper is dropped with the audio that it still holds back.
    fn speak(&self, phonemes: String, chunk_size: usize) -> Result<(), Stop> {
        let chunks = self.speaker.model.stream_synthesis(
            phonemes,
            chunk_size,
            self.chunking.chunk_padding,
            self.chunking.cancel_token.clone(),
        )?;
        let config = self.speaker.output_config.as_ref();
        let mut shaper = SentenceShaper::new(self.format, config);
        for chunk in chunks {
            self.check_wanted()?;
            shaper.hold(chunk?.into_vec());
            self.send_audio(shaper.release()?)?;
        }
        self.check_wanted()?;
        self.send_audio(shaper.finish()?)?;
        if let Some(silence) = appended_silence(self.format, config)? {
            self.send_audio(silence)?;
        }
        Ok(())
    }

    fn check_wanted(&self) -> Result<(), Stop> {
        if self.chunking.cancel_token.is_cancelled() || self.sender.is_disconnected() {
            return Err(Stop::Unwanted);
        }
        Ok(())
    }

    fn send_audio(&self, samples: AudioSamples) -> Result<(), Stop> {
        if !samples.is_empty() {
            self.sender.send(Ok(samples))?;
        }
        Ok(())
    }
}

fn worker_panicked(payload: &(dyn Any + Send)) -> DengjenError {
    let message = panic_message(payload);
    tracing::error!(%message, "synthesis worker panicked");
    DengjenError::InferenceError(format!("synthesis worker panicked: {message}"))
}

/// Chunks grow with the sentence index up to `MAX_CHUNK_GROWTH`, then hold, and never exceed
/// `MAX_STREAM_CHUNK_SIZE`: the first sentence starts playback soonest, and later ones have
/// earlier audio to cover a longer wait.
fn grown_chunk_size(base: usize, sentence_index: usize) -> usize {
    base.saturating_mul(1 + sentence_index.min(MAX_CHUNK_GROWTH))
        .min(MAX_STREAM_CHUNK_SIZE)
}
