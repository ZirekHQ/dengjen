//! The one-shot model: a single network from phoneme ids to audio.

use crate::config::ModelConfig;
use crate::encoding::TokenIds;
use crate::inputs::{
    detect_input_slots, ensure_language_id_resolvable, first_output, inference_error, VitsInputSlot,
};
use crate::model_files::load_session;
use crate::synth_config::PiperSynthesisConfig;
use crate::voice::Voice;
use dengjen_tts_core::UnknownSymbol;
use dengjen_tts_core::{
    lock_ignoring_poison, Audio, AudioInfo, ConfinedFolder, DengjenAudioResult, DengjenModel,
    DengjenResult, Phonemes, SynthesisConfig,
};
use ort::session::{RunOptions, Session};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Non-streaming Piper / Piper-Plus VITS synthesis model.
///
/// For `openjtalk` voices whose ONNX graph declares a `prosody_features` input, sentences returned
/// by [`DengjenModel::phonemize_text`] carry an inline tab-separated Kurihara prosody trailer
/// (`"{phonemes}\t{a1},{a2},{a3};..."`, one triple per phoneme token) so per-occurrence prosody
/// travels with each sentence across batch and parallel synthesis; `speak_one_sentence` and
/// `speak_batch` also accept plain untagged OpenJTalk phoneme strings (defaulting prosody to zero).
pub struct VitsModel {
    voice: Voice,
    input_slots: Vec<VitsInputSlot>,
    session: Mutex<Session>,
    /// The options of the inference running now, so [`DengjenModel::interrupt`] can stop it
    /// from another thread.
    running: Mutex<Option<Arc<RunOptions>>>,
}

impl VitsModel {
    /// Loads the voice config at `config_path` and the network at `onnx_path`.
    ///
    /// # Errors
    ///
    /// Returns an error if either file cannot be loaded, if the network's inputs are not a
    /// supported VITS signature, or if a phonemizer the voice needs is not available.
    pub fn new(config_path: PathBuf, onnx_path: &Path) -> DengjenResult<Self> {
        let config = ModelConfig::load(&config_path)?;
        let folder = ConfinedFolder::containing(&config_path);
        Self::from_config(config, &folder, load_session(onnx_path)?)
    }

    pub(crate) fn from_config(
        config: ModelConfig,
        folder: &ConfinedFolder,
        session: Session,
    ) -> DengjenResult<Self> {
        let input_slots = detect_input_slots(&session, config.num_speakers)?;
        ensure_language_id_resolvable(&config, &input_slots)?;
        let records_prosody = input_slots.contains(&VitsInputSlot::ProsodyFeatures);
        Ok(Self {
            voice: Voice::load(config, folder, records_prosody)?,
            input_slots,
            session: Mutex::new(session),
            running: Mutex::new(None),
        })
    }

    /// Synthesizes one sentence, with run options that [`DengjenModel::interrupt`] can terminate
    /// while the run is in progress.
    fn synthesize(&self, phonemes: &str, tokens: TokenIds) -> DengjenAudioResult {
        let inputs = self
            .voice
            .session_inputs(&self.input_slots, phonemes, tokens)?;
        let options = Arc::new(RunOptions::new().map_err(inference_error)?);

        let mut session = lock_ignoring_poison(&self.session);
        *lock_ignoring_poison(&self.running) = Some(Arc::clone(&options));
        let started_at = Instant::now();
        let result = session.run_with_options(inputs.as_slice(), &*options);
        *lock_ignoring_poison(&self.running) = None;
        let outputs = result.map_err(inference_error)?;
        let inference_ms = started_at.elapsed().as_millis() as f32;

        let audio = first_output(&outputs)?;
        let (_, samples) = audio.try_extract_tensor::<f32>().map_err(inference_error)?;
        Ok(Audio::new(
            samples.to_vec().into(),
            self.voice.sample_rate(),
            Some(inference_ms),
        ))
    }
}

impl DengjenModel for VitsModel {
    /// Phonemizes `text` into per-sentence strings.
    ///
    /// For `openjtalk` voices whose ONNX graph declares `prosody_features`, each returned sentence
    /// appends a tab-separated prosody trailer, one triple per phoneme (`"{phonemes}\t{a1},{a2},{a3};..."`);
    /// voices without `prosody_features` emit plain phoneme strings.
    #[tracing::instrument(
        target = "dengjen_tts_piper::inference",
        skip(self, text),
        fields(text_len = text.len()),
        err
    )]
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        self.voice.phonemize(text)
    }

    fn unknown_phoneme(&self, phonemes: &str) -> DengjenResult<Option<UnknownSymbol>> {
        Ok(self
            .voice
            .unknown_phoneme(phonemes)
            .map(UnknownSymbol::Phoneme))
    }

    fn sound_set(&self) -> DengjenResult<Vec<String>> {
        Ok(self.voice.sound_set())
    }

    #[tracing::instrument(
        target = "dengjen_tts_piper::inference",
        skip(self, phoneme_batches),
        fields(batch_len = phoneme_batches.len()),
        err
    )]
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        let tokens = self.voice.token_ids()?;
        phoneme_batches
            .iter()
            .map(|phonemes| self.synthesize(phonemes, tokens))
            .collect()
    }

    #[tracing::instrument(
        target = "dengjen_tts_piper::inference",
        skip(self, phonemes),
        fields(phonemes_len = phonemes.len()),
        err
    )]
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.synthesize(&phonemes, self.voice.token_ids()?)
    }

    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some((&self.voice.factory_synthesis_config()).into()))
    }

    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some((&self.voice.synthesis_config()).into()))
    }

    fn set_fallback_synthesis_config(&self, config: &SynthesisConfig) -> DengjenResult<()> {
        self.voice
            .set_synthesis_config(&PiperSynthesisConfig::from(config))
    }

    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(Some(self.voice.language_code().to_string()))
    }

    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(self.voice.speakers()))
    }

    fn speaker_name_to_id(&self, name: &str) -> DengjenResult<Option<i64>> {
        Ok(self.voice.speaker_id(name))
    }

    fn properties(&self) -> DengjenResult<HashMap<String, String>> {
        Ok(self.voice.properties())
    }

    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(self.voice.audio_info())
    }

    /// Terminates the run in progress, if any; the next run gets fresh options so it is unaffected.
    fn interrupt(&self) -> bool {
        lock_ignoring_poison(&self.running)
            .as_ref()
            .is_some_and(|options| options.terminate().is_ok())
    }
}
