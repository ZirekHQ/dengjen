//! The MeloTTS model.

use crate::config::{InferenceConfig, MeloVoiceConfig};
use crate::network::MeloNetwork;
use crate::phone_sequence::{sentence_to_text, PhoneIds};
use crate::phonemize::Phonemizer;
use crate::synth_config::MeloSynthesisConfig;
use dengjen_tts_core::{
    lock_ignoring_poison, Audio, AudioInfo, ConfinedFolder, DengjenAudioResult, DengjenError,
    DengjenModel, DengjenResult, Phonemes, SynthesisConfig, UnknownSymbol,
};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) struct MeloTtsModel {
    phonemizer: Phonemizer,
    network: MeloNetwork,
    phone_ids: PhoneIds,
    speakers: HashMap<i64, String>,
    sample_rate: usize,
    voice_settings: MeloSynthesisConfig,
    fallback_config: Mutex<Option<SynthesisConfig>>,
}

impl MeloTtsModel {
    /// Loads the files of `config`, which must be inside `folder`.
    pub(crate) fn load(config: MeloVoiceConfig, folder: &ConfinedFolder) -> DengjenResult<Self> {
        let phonemizer = Phonemizer::load(config.phonemizer, folder)?;
        let network = MeloNetwork::load(folder, &config.model_path)?;
        let phone_ids = PhoneIds::new(config.phone_id_map, config.tone_id_map);
        warn_about_missing_symbols(&phone_ids);
        Ok(Self {
            phonemizer,
            network,
            phone_ids,
            speakers: names_by_id(config.speaker_id_map),
            sample_rate: config.audio.sample_rate as usize,
            voice_settings: voice_settings(config.default_speaker_id, &config.inference),
            fallback_config: Mutex::new(None),
        })
    }

    fn current_settings(&self) -> MeloSynthesisConfig {
        let fallback = lock_ignoring_poison(&self.fallback_config);
        self.voice_settings
            .overridden_by(fallback.as_ref().unwrap_or(&SynthesisConfig::default()))
    }
}

fn warn_about_missing_symbols(phone_ids: &PhoneIds) {
    let missing = phone_ids.missing_symbols();
    if !missing.is_empty() {
        tracing::warn!(
            "The voice config gives no id to `{}` in `phone_id_map`; id 0 is used",
            missing.join("`, `")
        );
    }
}

fn names_by_id(ids_by_name: HashMap<String, i64>) -> HashMap<i64, String> {
    ids_by_name
        .into_iter()
        .map(|(name, id)| (id, name))
        .collect()
}

fn voice_settings(speaker: Option<i64>, inference: &InferenceConfig) -> MeloSynthesisConfig {
    MeloSynthesisConfig {
        speaker,
        noise_scale: inference.noise_scale,
        length_scale: inference.length_scale,
        noise_scale_w: inference.noise_scale_w,
    }
}

impl DengjenModel for MeloTtsModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: self.sample_rate,
            num_channels: 1,
            sample_width: 2,
        })
    }

    #[tracing::instrument(
        target = "dengjen_tts_melotts",
        skip(self, text),
        fields(text_len = text.len()),
        err
    )]
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        let sentences = self.phonemizer.sentences(text)?;
        let lines: Vec<String> = sentences.iter().map(|s| sentence_to_text(s)).collect();
        Ok(lines.into())
    }

    fn unknown_phoneme(&self, phonemes: &str) -> DengjenResult<Option<UnknownSymbol>> {
        Ok(self.phone_ids.unknown_symbol(phonemes))
    }

    fn sound_set(&self) -> DengjenResult<Vec<String>> {
        Ok(self.phone_ids.sound_set())
    }

    // No `err`: `speak_one_sentence` already logs the failure.
    #[tracing::instrument(
        target = "dengjen_tts_melotts",
        skip(self, phoneme_batches),
        fields(batch_len = phoneme_batches.len())
    )]
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .into_iter()
            .map(|phonemes| self.speak_one_sentence(phonemes))
            .collect()
    }

    #[tracing::instrument(
        target = "dengjen_tts_melotts",
        skip(self, phonemes),
        fields(phonemes_len = phonemes.len()),
        err
    )]
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        let sequence = self.phone_ids.encode(&phonemes);
        let samples = self
            .network
            .synthesize(sequence, &self.current_settings())?;
        Ok(Audio::new(samples.into(), self.sample_rate, None))
    }

    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some((&self.voice_settings).into()))
    }

    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(lock_ignoring_poison(&self.fallback_config).clone())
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
        *lock_ignoring_poison(&self.fallback_config) = Some(synthesis_config.clone());
        Ok(())
    }

    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
}
