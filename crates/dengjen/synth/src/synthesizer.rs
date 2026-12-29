//! The entry point: a model plus every way to get speech out of it (RULE-117, RULE-174).

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;

use dengjen_audio_ops::write_wave_samples_to_file;
use dengjen_tts_core::{
    Audio, AudioInfo, AudioSamples, AudioStreamIterator, CancellationToken, DengjenAudioResult,
    DengjenError, DengjenModel, DengjenResult, Phonemes, SynthesisConfig, UnknownSymbol,
};

use crate::output_config::AudioOutputConfig;
use crate::realtime::{Chunking, RealtimeSpeechStream};
use crate::sentence_streams::{
    DengjenSpeechStreamBatched, DengjenSpeechStreamLazy, DengjenSpeechStreamParallel, Input,
    Speaker,
};

/// How [`DengjenSpeechSynthesizer::synthesize_samples`] spreads the work.
#[non_exhaustive]
pub enum StreamMode {
    /// One sentence at a time, on demand.
    Lazy,
    /// All sentences at once, before the stream is returned.
    Parallel,
    /// Chunks of a sentence as the model makes them.
    Realtime {
        /// Size of the first sentence's chunks, in the model's own unit. Later ones grow.
        chunk_size: usize,
        /// Context around each chunk, in the model's own unit.
        chunk_padding: usize,
        /// Stops the request when cancelled.
        cancel_token: CancellationToken,
    },
    /// `batch_size` sentences at once, batch by batch on demand.
    Batched {
        /// Number of sentences in a batch.
        batch_size: NonZeroUsize,
    },
}

/// The samples of any [`StreamMode`].
#[non_exhaustive]
pub enum AudioChunkStream {
    /// From [`StreamMode::Lazy`].
    Lazy(DengjenSpeechStreamLazy),
    /// From [`StreamMode::Parallel`].
    Parallel(DengjenSpeechStreamParallel),
    /// From [`StreamMode::Realtime`].
    Realtime(RealtimeSpeechStream),
    /// From [`StreamMode::Batched`].
    Batched(DengjenSpeechStreamBatched),
}

impl Iterator for AudioChunkStream {
    type Item = DengjenResult<AudioSamples>;

    fn next(&mut self) -> Option<Self::Item> {
        let sentence = match self {
            Self::Realtime(stream) => return stream.next(),
            Self::Lazy(stream) => stream.next(),
            Self::Parallel(stream) => stream.next(),
            Self::Batched(stream) => stream.next(),
        };
        sentence.map(|result| result.map(|audio| audio.samples))
    }
}

/// Speaks text with one model.
///
/// Its own [`DengjenModel`] methods pass straight through to that model.
pub struct DengjenSpeechSynthesizer {
    model: Arc<dyn DengjenModel + Send + Sync>,
}

impl DengjenSpeechSynthesizer {
    /// Wraps `model` without calling it.
    ///
    /// # Errors
    ///
    /// None today.
    pub fn new(model: Arc<dyn DengjenModel + Sync + Send>) -> DengjenResult<Self> {
        Ok(Self { model })
    }

    /// Stops the model's inference running on another thread now; see
    /// [`DengjenModel::interrupt`].
    pub fn interrupt(&self) -> bool {
        self.model.interrupt()
    }

    /// Returns another handle to the same model.
    pub fn clone_model(&self) -> Arc<dyn DengjenModel + Send + Sync> {
        Arc::clone(&self.model)
    }

    fn speaker(&self, output_config: Option<AudioOutputConfig>) -> Speaker {
        Speaker {
            model: self.clone_model(),
            output_config,
        }
    }

    /// Speaks one sentence at a time, on demand.
    ///
    /// # Errors
    ///
    /// Returns the model's error when it cannot turn `text` into phonemes.
    pub fn synthesize_lazy(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<DengjenSpeechStreamLazy> {
        DengjenSpeechStreamLazy::new(self.speaker(output_config), Input::Text(&text))
    }

    /// Speaks the phonemes of one sentence, on demand, without phonemizing. It does not check
    /// `phonemes`, and the voice drops or replaces a symbol that it does not know: check first
    /// with [`unknown_phoneme`](DengjenModel::unknown_phoneme).
    ///
    /// # Errors
    ///
    /// Returns an error when the stream cannot be built.
    pub fn synthesize_phonemes(
        &self,
        phonemes: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<DengjenSpeechStreamLazy> {
        DengjenSpeechStreamLazy::new(self.speaker(output_config), Input::Phonemes(phonemes))
    }

    /// [`synthesize_streamed`](Self::synthesize_streamed) for the phonemes of one sentence. It
    /// does not check `phonemes`, and the voice drops or replaces a symbol that it does not know:
    /// check first with [`unknown_phoneme`](DengjenModel::unknown_phoneme).
    ///
    /// # Errors
    ///
    /// Returns the model's error when it cannot describe its audio, or the
    /// [`synthesis_thread_pool`](crate::synthesis_thread_pool) error.
    pub fn synthesize_phonemes_streamed(
        &self,
        phonemes: String,
        output_config: Option<AudioOutputConfig>,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<RealtimeSpeechStream> {
        let chunking = Chunking {
            chunk_size,
            chunk_padding,
            cancel_token,
        };
        let input = Input::Phonemes(phonemes);
        RealtimeSpeechStream::new(self.speaker(output_config), input, chunking)
    }

    /// Speaks all sentences at once and returns when the last one is done.
    ///
    /// # Errors
    ///
    /// Returns the model's error when it cannot turn `text` into phonemes, or the
    /// [`synthesis_thread_pool`](crate::synthesis_thread_pool) error.
    pub fn synthesize_parallel(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<DengjenSpeechStreamParallel> {
        DengjenSpeechStreamParallel::new(&self.speaker(output_config), &text)
    }

    /// Speaks `batch_size` sentences at once, batch by batch on demand.
    ///
    /// # Errors
    ///
    /// Returns the model's error when it cannot turn `text` into phonemes.
    pub fn synthesize_batched(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
        batch_size: NonZeroUsize,
    ) -> DengjenResult<DengjenSpeechStreamBatched> {
        DengjenSpeechStreamBatched::new(self.speaker(output_config), &text, batch_size)
    }

    /// Yields audio while each sentence is still being spoken; see [`StreamMode::Realtime`] for
    /// the parameters.
    ///
    /// # Errors
    ///
    /// Returns the model's error when it cannot describe its audio or turn `text` into phonemes,
    /// or the [`synthesis_thread_pool`](crate::synthesis_thread_pool) error.
    pub fn synthesize_streamed(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<RealtimeSpeechStream> {
        let chunking = Chunking {
            chunk_size,
            chunk_padding,
            cancel_token,
        };
        RealtimeSpeechStream::new(self.speaker(output_config), Input::Text(&text), chunking)
    }

    /// Speaks `text` in the given mode and yields only the samples.
    ///
    /// # Errors
    ///
    /// Returns the error of the method for that mode.
    pub fn synthesize_samples(
        &self,
        text: String,
        output_config: Option<AudioOutputConfig>,
        mode: StreamMode,
    ) -> DengjenResult<AudioChunkStream> {
        match mode {
            StreamMode::Lazy => self
                .synthesize_lazy(text, output_config)
                .map(AudioChunkStream::Lazy),
            StreamMode::Parallel => self
                .synthesize_parallel(text, output_config)
                .map(AudioChunkStream::Parallel),
            StreamMode::Batched { batch_size } => self
                .synthesize_batched(text, output_config, batch_size)
                .map(AudioChunkStream::Batched),
            StreamMode::Realtime {
                chunk_size,
                chunk_padding,
                cancel_token,
            } => self
                .synthesize_streamed(text, output_config, chunk_size, chunk_padding, cancel_token)
                .map(AudioChunkStream::Realtime),
        }
    }

    /// Speaks `text` into a WAV file.
    ///
    /// # Errors
    ///
    /// Returns the first synthesis error, [`DengjenError::OperationError`] when there is no speech
    /// or the audio format does not fit a WAV header, or the write error. The file is not created
    /// before synthesis succeeds.
    pub fn synthesize_to_file(
        &self,
        filename: &Path,
        text: String,
        output_config: Option<AudioOutputConfig>,
    ) -> DengjenResult<()> {
        let mut speech = AudioSamples::default();
        for audio in self.synthesize_parallel(text, output_config)? {
            speech.merge(audio?.samples);
        }
        if speech.is_empty() {
            let message = "No speech data to write".to_string();
            return Err(DengjenError::OperationError(message));
        }
        write_wav(filename, &speech, &self.model.audio_output_info()?)
    }
}

fn write_wav(filename: &Path, speech: &AudioSamples, info: &AudioInfo) -> DengjenResult<()> {
    let header_field = |value: usize, what: &str| {
        u32::try_from(value)
            .map_err(|_| DengjenError::OperationError(format!("{what} {value} is out of range")))
    };
    write_wave_samples_to_file(
        filename,
        speech.to_i16_vec().iter(),
        header_field(info.sample_rate, "sample rate")?,
        header_field(info.num_channels, "channel count")?,
        header_field(info.sample_width, "sample width")?,
    )?;
    Ok(())
}

impl DengjenModel for DengjenSpeechSynthesizer {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        self.model.audio_output_info()
    }

    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        self.model.phonemize_text(text)
    }

    fn unknown_phoneme(&self, phonemes: &str) -> DengjenResult<Option<UnknownSymbol>> {
        self.model.unknown_phoneme(phonemes)
    }

    fn sound_set(&self) -> DengjenResult<Vec<String>> {
        self.model.sound_set()
    }

    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        self.model.speak_batch(phoneme_batches)
    }

    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.model.speak_one_sentence(phonemes)
    }

    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        self.model.get_default_synthesis_config()
    }

    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        self.model.get_fallback_synthesis_config()
    }

    fn set_fallback_synthesis_config(
        &self,
        synthesis_config: &SynthesisConfig,
    ) -> DengjenResult<()> {
        self.model.set_fallback_synthesis_config(synthesis_config)
    }

    fn get_language(&self) -> DengjenResult<Option<String>> {
        self.model.get_language()
    }

    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        self.model.get_speakers()
    }

    fn properties(&self) -> DengjenResult<HashMap<String, String>> {
        self.model.properties()
    }

    fn supports_streaming_output(&self) -> bool {
        self.model.supports_streaming_output()
    }

    fn stream_synthesis<'a>(
        &'a self,
        phonemes: String,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'a>> {
        self.model
            .stream_synthesis(phonemes, chunk_size, chunk_padding, cancel_token)
    }
}
