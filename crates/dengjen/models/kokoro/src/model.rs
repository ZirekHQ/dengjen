//! The Kokoro model.

use crate::config::KokoroVoiceConfig;
#[cfg(feature = "japanese")]
use crate::japanese::JapaneseDictionary;
use crate::phonemize::{espeak_language_for_voice, text_to_kokoro_phonemes};
use crate::streaming::stream;
use crate::token_pieces::split_tokens;
use crate::vocab::Vocab;
use crate::voice_files::Confinement;
use crate::voice_style::{VoiceStyles, STYLE_ROWS};
use dengjen_tts_core::{
    lock_ignoring_poison, read_ignoring_poison, write_ignoring_poison, Audio, AudioInfo,
    AudioStreamIterator, CancellationToken, ConfinedFolder, DengjenAudioResult, DengjenError,
    DengjenModel, DengjenResult, Phonemes, SynthesisConfig, UnknownSymbol,
};
use ndarray::{Array, Array1, Array2, Dimension};
use ort::session::{Session, SessionOutputs};
use ort::value::{PrimitiveTensorElementType, Tensor};
use std::collections::HashMap;
use std::fmt::Debug;
use std::num::NonZeroUsize;
use std::sync::{Mutex, RwLock};

const SAMPLES_PER_CHUNK_UNIT: NonZeroUsize = NonZeroUsize::new(256).unwrap();
const SPEED: f32 = 1.0;
const MAX_PIECE_LEN: usize = STYLE_ROWS;

/// A loaded Kokoro network with its vocabulary and voices.
pub struct KokoroModel {
    session: Mutex<Session>,
    vocab: Vocab,
    voice_styles: VoiceStyles,
    sample_rate: u32,
    default_voice: String,
    speakers: HashMap<i64, String>,
    fallback_config: RwLock<SynthesisConfig>,
    #[cfg(feature = "japanese")]
    japanese: Option<JapaneseDictionary>,
}

impl KokoroModel {
    /// Loads a voice whose files may lie in different folders. No file may be a symlink out of its
    /// own folder.
    ///
    /// # Errors
    ///
    /// - [`DengjenError::InvalidConfiguration`] if a file is a link that leaves its folder, or its
    ///   path is not valid UTF-8.
    /// - [`DengjenError::FailedToLoadResource`] if a file is missing or damaged, if the network keeps
    ///   its weights in a separate file or is in the ORT format, if the config names no voice, or if
    ///   ONNX Runtime cannot be set up. With the `japanese` feature, also if a voice id starts with
    ///   `j` and `DENGJEN_JA_DICT_DIR` is set to a dictionary that cannot be loaded.
    pub fn from_config(config: KokoroVoiceConfig) -> DengjenResult<Self> {
        Self::load(config, Confinement::OwnFolder)
    }

    pub(crate) fn from_voice_folder(
        config: KokoroVoiceConfig,
        folder: &ConfinedFolder,
    ) -> DengjenResult<Self> {
        Self::load(config, Confinement::VoiceFolder(folder))
    }

    fn load(config: KokoroVoiceConfig, confinement: Confinement<'_>) -> DengjenResult<Self> {
        let session = confinement.file(config.model_path).load_network()?;
        let vocab = Vocab::read(&confinement.file(config.vocab_path))?;
        let voice_styles = VoiceStyles::read(confinement, &config.voices_dir, &config.voices)?;
        Ok(Self {
            session: Mutex::new(session),
            vocab,
            voice_styles,
            sample_rate: config.sample_rate,
            default_voice: first_voice(&config.voices)?,
            #[cfg(feature = "japanese")]
            japanese: JapaneseDictionary::for_voices(&config.voices)?,
            speakers: (0..).zip(config.voices).collect(),
            fallback_config: RwLock::new(SynthesisConfig::default()),
        })
    }

    fn current_voice(&self) -> &str {
        read_ignoring_poison(&self.fallback_config)
            .speaker
            .and_then(|id| self.speakers.get(&id))
            .unwrap_or(&self.default_voice)
    }

    fn synthesize(&self, phonemes: &str) -> DengjenAudioResult {
        let tokens = self.vocab.tokenize(phonemes);
        let mut samples = Vec::new();
        for piece in self.synthesize_pieces(&tokens) {
            samples.extend(piece?);
        }
        Ok(Audio::new(samples.into(), self.sample_rate as usize, None))
    }

    /// Yields the audio of each piece of `tokens`, spoken by the voice selected at that moment.
    fn synthesize_pieces<'a>(
        &'a self,
        tokens: &'a [i64],
    ) -> impl Iterator<Item = DengjenResult<Vec<f32>>> + 'a {
        let space_id = self.vocab.tokenize(" ").first().copied();
        split_tokens(tokens, MAX_PIECE_LEN, space_id)
            .into_iter()
            .map(|piece| self.synthesize_piece(piece))
    }

    fn synthesize_piece(&self, piece: &[i64]) -> DengjenResult<Vec<f32>> {
        let framed = [&[self.vocab.bos_id()], piece, &[self.vocab.eos_id()]].concat();
        let style = self
            .voice_styles
            .style_for(self.current_voice(), framed.len())?;
        let ids = Array2::from_shape_vec((1, framed.len()), framed).map_err(with_message)?;
        self.run_network(tensor(ids)?, tensor(style)?)
    }

    fn run_network(&self, ids: Tensor<i64>, style: Tensor<f32>) -> DengjenResult<Vec<f32>> {
        let speed = tensor(Array1::from_elem(1, SPEED))?;
        let mut session = lock_ignoring_poison(&self.session);
        let outputs = session
            .run(ort::inputs![ids, style, speed])
            .map_err(|cause| inference_error(format!("Kokoro inference failed: {cause}")))?;
        first_output(&outputs)
    }
}

fn first_voice(voices: &[String]) -> DengjenResult<String> {
    voices
        .first()
        .cloned()
        .ok_or_else(|| DengjenError::FailedToLoadResource("No voices in config".to_string()))
}

fn tensor<T, D>(values: Array<T, D>) -> DengjenResult<Tensor<T>>
where
    T: PrimitiveTensorElementType + Debug + Clone + 'static,
    D: Dimension + 'static,
{
    Tensor::from_array(values).map_err(with_message)
}

fn first_output(outputs: &SessionOutputs<'_>) -> DengjenResult<Vec<f32>> {
    let output = outputs
        .values()
        .next()
        .ok_or_else(|| inference_error("Kokoro inference returned no outputs".to_string()))?;
    let (_, samples) = output
        .try_extract_tensor::<f32>()
        .map_err(|cause| inference_error(format!("Failed to extract Kokoro output: {cause}")))?;
    Ok(samples.to_vec())
}

fn with_message(cause: impl ToString) -> DengjenError {
    DengjenError::with_message(cause.to_string())
}

fn inference_error(message: String) -> DengjenError {
    DengjenError::InferenceError(message)
}

impl DengjenModel for KokoroModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: self.sample_rate as usize,
            num_channels: 1,
            sample_width: 2,
        })
    }

    #[tracing::instrument(
        target = "dengjen_tts_kokoro::inference",
        skip(self, text),
        fields(text_len = text.len()),
        err
    )]
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        let language = espeak_language_for_voice(self.current_voice())?;
        #[cfg(feature = "japanese")]
        if let (Some(dictionary), "ja") = (&self.japanese, language) {
            return Ok(dictionary.phonemize(text)?.into());
        }
        Ok(text_to_kokoro_phonemes(text, language)?.into())
    }

    fn unknown_phoneme(&self, phonemes: &str) -> DengjenResult<Option<UnknownSymbol>> {
        Ok(self
            .vocab
            .unknown_symbol(phonemes)
            .map(UnknownSymbol::Phoneme))
    }

    fn sound_set(&self) -> DengjenResult<Vec<String>> {
        Ok(self.vocab.sound_set())
    }

    #[tracing::instrument(
        target = "dengjen_tts_kokoro::inference",
        skip(self, phoneme_batches),
        fields(batch_len = phoneme_batches.len()),
        err
    )]
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .iter()
            .map(|phonemes| self.synthesize(phonemes))
            .collect()
    }

    #[tracing::instrument(
        target = "dengjen_tts_kokoro::inference",
        skip(self, phonemes),
        fields(phonemes_len = phonemes.len()),
        err
    )]
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.synthesize(&phonemes)
    }

    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(SynthesisConfig {
            speaker: Some(0),
            parameters: HashMap::new(),
        }))
    }

    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(read_ignoring_poison(&self.fallback_config).clone()))
    }

    fn set_fallback_synthesis_config(
        &self,
        synthesis_config: &SynthesisConfig,
    ) -> DengjenResult<()> {
        let speaker = synthesis_config.speaker;
        if let Some(unknown) = speaker.filter(|id| !self.speakers.contains_key(id)) {
            return Err(DengjenError::InvalidConfiguration(format!(
                "No speaker was found with the given id `{unknown}`"
            )));
        }
        *write_ignoring_poison(&self.fallback_config) = synthesis_config.clone();
        Ok(())
    }

    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }

    fn supports_streaming_output(&self) -> bool {
        true
    }

    /// Synthesizes the whole of `phonemes`, then yields it in chunks. The chunk padding is ignored.
    #[tracing::instrument(
        target = "dengjen_tts_kokoro::inference",
        skip(self, phonemes, cancel_token),
        fields(phonemes_len = phonemes.len(), chunk_size),
        err
    )]
    fn stream_synthesis(
        &self,
        phonemes: String,
        chunk_size: usize,
        _chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        let chunk_size = NonZeroUsize::new(chunk_size).ok_or_else(|| {
            DengjenError::UnsupportedOperation("chunk_size must be greater than 0".to_string())
        })?;
        if cancel_token.is_cancelled() {
            return Ok(Box::new(std::iter::empty()));
        }
        let samples = self.synthesize(&phonemes)?.samples;
        let chunk_len = chunk_size.saturating_mul(SAMPLES_PER_CHUNK_UNIT);
        Ok(Box::new(stream(samples, chunk_len, cancel_token)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{RefUnwindSafe, UnwindSafe};
    use std::path::Path;

    #[test]
    fn the_model_is_unwind_safe() {
        fn assert_unwind_safe<T: UnwindSafe + RefUnwindSafe>() {}
        assert_unwind_safe::<KokoroModel>();
    }

    /// A model of the echo network. Every style value of the first voice is 1, of the second 2.
    fn two_voices(folder: &Path) -> KokoroModel {
        let voices = ["af_x", "bf_y"].map(String::from).to_vec();
        for (name, value) in voices.iter().zip([1.0f32, 2.0]) {
            let bytes = value.to_le_bytes().repeat(STYLE_ROWS * 256);
            std::fs::write(folder.join(format!("{name}.bin")), bytes).unwrap();
        }
        let vocab_path = folder.join("tokenizer.json");
        std::fs::write(&vocab_path, r#"{"model": {"vocab": {"$": 0, "a": 2}}}"#).unwrap();
        KokoroModel::from_config(KokoroVoiceConfig {
            model_path: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/echo.onnx"),
            voices_dir: folder.to_path_buf(),
            vocab_path,
            sample_rate: 24000,
            voices,
        })
        .unwrap()
    }

    #[test]
    fn rule169_the_voice_is_read_again_for_each_piece_of_one_sentence() {
        let folder = tempfile::tempdir().unwrap();
        let model = two_voices(folder.path());
        let tokens = vec![2; MAX_PIECE_LEN * 2];
        let second_voice = SynthesisConfig {
            speaker: Some(1),
            ..Default::default()
        };
        let mut pieces = model.synthesize_pieces(&tokens);
        let first = pieces.next().unwrap().unwrap();
        model.set_fallback_synthesis_config(&second_voice).unwrap();
        let second = pieces.next().unwrap().unwrap();
        let style = MAX_PIECE_LEN + 2;
        assert_eq!([first[style], second[style]], [1.0, 2.0]);
        assert!(pieces.next().is_none());
    }
}
