//! Streams that yield one finished sentence at a time (RULE-174, RULE-219).

use std::num::NonZeroUsize;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;
use std::vec;

use dengjen_tts_core::{Audio, DengjenAudioResult, DengjenModel, DengjenResult};
use rayon::prelude::*;
use tracing::Span;

use crate::chunk_trace::trace_chunk;
use crate::output_config::AudioOutputConfig;
use crate::pool::synthesis_thread_pool;
use crate::shaping::shape_sentence;

/// A model and the settings that every sentence of one request shares.
pub(crate) struct Speaker {
    pub(crate) model: Arc<dyn DengjenModel + Send + Sync>,
    pub(crate) output_config: Option<AudioOutputConfig>,
}

/// What a request asks to speak.
pub(crate) enum Input<'a> {
    /// Text that the model turns into sentences of phonemes.
    Text(&'a str),
    /// The phonemes of one sentence.
    Phonemes(String),
}

impl Speaker {
    pub(crate) fn sentences(&self, input: Input<'_>) -> DengjenResult<Vec<String>> {
        match input {
            Input::Text(text) => Ok(self.model.phonemize_text(text)?.to_vec()),
            Input::Phonemes(phonemes) => Ok(vec![phonemes]),
        }
    }

    fn speak(&self, chunk_index: usize, phonemes: String) -> DengjenAudioResult {
        trace_chunk(chunk_index, Audio::len, || {
            let audio = self.model.speak_one_sentence(phonemes)?;
            shape_sentence(audio, self.output_config.as_ref())
        })
    }

    /// Speaks `sentences` at the same time on the synthesis pool and returns them in order.
    fn speak_together(
        &self,
        span: &Span,
        first_index: usize,
        sentences: Vec<String>,
    ) -> DengjenResult<Vec<DengjenAudioResult>> {
        let speak =
            |(offset, phonemes)| span.in_scope(|| self.speak(first_index + offset, phonemes));
        let pool = synthesis_thread_pool()?;
        Ok(pool.install(|| sentences.into_par_iter().enumerate().map(speak).collect()))
    }
}

/// Speaks each sentence when the caller asks for it. A failed sentence does not end the stream.
pub struct DengjenSpeechStreamLazy {
    speaker: Speaker,
    pending: std::iter::Enumerate<vec::IntoIter<String>>,
    span: Span,
}

impl DengjenSpeechStreamLazy {
    pub(crate) fn new(speaker: Speaker, input: Input<'_>) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "lazy");
        let sentences = span.in_scope(|| speaker.sentences(input))?;
        Ok(Self {
            speaker,
            pending: sentences.into_iter().enumerate(),
            span,
        })
    }
}

impl Iterator for DengjenSpeechStreamLazy {
    type Item = DengjenAudioResult;

    fn next(&mut self) -> Option<Self::Item> {
        let (index, phonemes) = self.pending.next()?;
        Some(self.span.in_scope(|| self.speaker.speak(index, phonemes)))
    }
}

/// Speaks all sentences at once, before the stream is returned. A failed sentence does not end the
/// stream; without a thread pool, creating the stream fails.
#[must_use]
pub struct DengjenSpeechStreamParallel {
    finished: vec::IntoIter<DengjenAudioResult>,
    /// Keeps the request's span open for the stream's lifetime.
    _span: Span,
}

impl DengjenSpeechStreamParallel {
    pub(crate) fn new(speaker: &Speaker, text: &str) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "parallel");
        let sentences = span.in_scope(|| speaker.sentences(Input::Text(text)))?;
        let finished = speaker.speak_together(&span, 0, sentences)?;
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

/// Speaks `batch_size` sentences at once, and the next batch when the caller asks for it. A failed
/// sentence does not end the stream; without a thread pool, the stream ends after one error.
pub struct DengjenSpeechStreamBatched {
    speaker: Speaker,
    pending: vec::IntoIter<String>,
    batch_size: NonZeroUsize,
    finished: vec::IntoIter<DengjenAudioResult>,
    next_index: usize,
    span: Span,
}

impl DengjenSpeechStreamBatched {
    pub(crate) fn new(
        speaker: Speaker,
        text: &str,
        batch_size: NonZeroUsize,
    ) -> DengjenResult<Self> {
        let span = tracing::info_span!("synthesis_request", mode = "batched");
        let sentences = span.in_scope(|| speaker.sentences(Input::Text(text)))?;
        Ok(Self {
            speaker,
            pending: sentences.into_iter(),
            batch_size,
            finished: Vec::new().into_iter(),
            next_index: 0,
            span,
        })
    }

    /// The next batch. Without a thread pool the stream ends after one error.
    fn speak_batch(&mut self) -> Vec<DengjenAudioResult> {
        let batch: Vec<_> = self.pending.by_ref().take(self.batch_size.get()).collect();
        let first_index = self.next_index;
        self.next_index += batch.len();
        self.speaker
            .speak_together(&self.span, first_index, batch)
            .unwrap_or_else(|error| {
                self.pending = Vec::new().into_iter();
                vec![Err(error)]
            })
    }
}

impl Iterator for DengjenSpeechStreamBatched {
    type Item = DengjenAudioResult;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished.len() == 0 && self.pending.len() > 0 {
            self.finished = self.speak_batch().into_iter();
        }
        self.finished.next()
    }
}

// `Span` holds a `dyn Subscriber`, which removes the automatic impls. The streams never expose a
// value that a panic left half-changed.
impl UnwindSafe for DengjenSpeechStreamParallel {}
impl RefUnwindSafe for DengjenSpeechStreamParallel {}
impl UnwindSafe for DengjenSpeechStreamBatched {}
impl RefUnwindSafe for DengjenSpeechStreamBatched {}
