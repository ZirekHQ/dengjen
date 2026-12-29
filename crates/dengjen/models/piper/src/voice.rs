//! What the one-shot and the streaming model share: the voice's config, its current synthesis
//! settings and its phonemizer engines.

use crate::config::ModelConfig;
use crate::encoding::{self, TokenIds};
use crate::inputs::{prepare_vits_session_inputs, VitsInputSlot};
use crate::phonemize::{phonemize_dispatch, PhonemeEngines};
use crate::synth_config::PiperSynthesisConfig;
use dengjen_phonemizer::Backend;
use dengjen_tts_core::{
    read_ignoring_poison, write_ignoring_poison, AudioInfo, DengjenError, DengjenResult, Phonemes,
};
use ort::session::SessionInputValue;
use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

pub(crate) struct Voice {
    config: ModelConfig,
    synth_config: RwLock<PiperSynthesisConfig>,
    speakers: HashMap<i64, String>,
    engines: PhonemeEngines,
}

impl Voice {
    /// Loads the phonemizer engines that `config` needs; paths in it are relative to `config_path`.
    pub(crate) fn load(
        config: ModelConfig,
        config_path: &Path,
        records_prosody: bool,
    ) -> DengjenResult<Self> {
        let engines = PhonemeEngines::load(&config, config_path, records_prosody)?;
        Ok(Self::with_engines(config, engines))
    }

    fn with_engines(config: ModelConfig, engines: PhonemeEngines) -> Self {
        let speakers = config
            .speaker_id_map
            .iter()
            .map(|(name, &id)| (id, name.clone()))
            .collect();
        Self {
            synth_config: RwLock::new(config.synthesis_defaults()),
            speakers,
            engines,
            config,
        }
    }

    pub(crate) fn token_ids(&self) -> DengjenResult<TokenIds> {
        TokenIds::from_map(&self.config.phoneme_id_map)
    }

    /// Encodes `phonemes` and builds the network inputs that `slots` asks for, using the current
    /// synthesis settings.
    pub(crate) fn session_inputs(
        &self,
        slots: &[VitsInputSlot],
        phonemes: &str,
        tokens: TokenIds,
    ) -> DengjenResult<Vec<SessionInputValue<'static>>> {
        let phoneme_ids = encoding::encode(
            self.config.effective_phoneme_type(),
            &self.config.phoneme_id_map,
            phonemes,
            tokens,
        );
        prepare_vits_session_inputs(
            &self.config,
            &self.synth_config,
            slots,
            phonemes,
            phoneme_ids,
        )
    }

    pub(crate) fn unknown_phoneme(&self, phonemes: &str) -> Option<char> {
        encoding::unknown_symbol(
            self.config.effective_phoneme_type(),
            &self.config.phoneme_id_map,
            phonemes,
        )
    }

    pub(crate) fn sound_set(&self) -> Vec<String> {
        encoding::sound_set(
            self.config.effective_phoneme_type(),
            &self.config.phoneme_id_map,
        )
    }

    pub(crate) fn phonemize(&self, text: &str) -> DengjenResult<Phonemes> {
        phonemize_dispatch(
            self.config.effective_phoneme_type(),
            text,
            &self.config.phoneme_id_map,
            &self.engines,
        )
        .unwrap_or_else(|| self.phonemize_by_language(text))
    }

    fn phonemize_by_language(&self, text: &str) -> DengjenResult<Phonemes> {
        let voice = &self.config.espeak.voice;
        let backend = self.config.espeak_backend();
        if backend == Backend::Espeak && !cfg!(feature = "espeak") {
            return Err(DengjenError::PhonemizationError(
                "This voice requires espeak-based phonemization, but the `espeak` feature (GPL-3.0-or-later, via espeak-ng) is disabled".to_string(),
            ));
        }
        #[cfg(feature = "espeak")]
        let diacritized = self.engines.diacritize(voice, text)?;
        #[cfg(feature = "espeak")]
        let text: &str = &diacritized;
        dengjen_phonemizer::phonemize(backend, text, voice)
    }

    /// The settings the voice was published with.
    pub(crate) fn factory_synthesis_config(&self) -> PiperSynthesisConfig {
        let speaker = (self.config.num_speakers > 1).then(|| self.config.default_speaker());
        PiperSynthesisConfig {
            speaker,
            ..self.config.synthesis_defaults()
        }
    }

    pub(crate) fn synthesis_config(&self) -> PiperSynthesisConfig {
        read_ignoring_poison(&self.synth_config).clone()
    }

    /// Replaces the scales, and the speaker when `requested` names one.
    ///
    /// # Errors
    ///
    /// [`DengjenError::InvalidConfiguration`] if the voice has no such speaker; the current
    /// settings then stay as they are.
    pub(crate) fn set_synthesis_config(
        &self,
        requested: &PiperSynthesisConfig,
    ) -> DengjenResult<()> {
        if let Some(id) = requested
            .speaker
            .filter(|id| !self.speakers.contains_key(id))
        {
            return Err(DengjenError::InvalidConfiguration(format!(
                "No speaker was found with the given id `{id}`"
            )));
        }
        let mut current = write_ignoring_poison(&self.synth_config);
        *current = PiperSynthesisConfig {
            speaker: requested.speaker.or(current.speaker),
            ..requested.clone()
        };
        Ok(())
    }

    pub(crate) fn speakers(&self) -> &HashMap<i64, String> {
        &self.speakers
    }

    pub(crate) fn speaker_id(&self, name: &str) -> Option<i64> {
        self.config.speaker_id_map.get(name).copied()
    }

    pub(crate) fn language_code(&self) -> &str {
        self.config.language_code()
    }

    pub(crate) fn properties(&self) -> HashMap<String, String> {
        let quality = self.config.audio.quality.as_deref().unwrap_or("unknown");
        HashMap::from([("quality".to_string(), quality.to_string())])
    }

    pub(crate) fn sample_rate(&self) -> usize {
        self.config.audio.sample_rate as usize
    }

    pub(crate) fn hop_length(&self) -> Option<usize> {
        self.config.hop_length
    }

    /// Both models produce mono 16-bit audio.
    pub(crate) fn audio_info(&self) -> AudioInfo {
        AudioInfo {
            sample_rate: self.sample_rate(),
            num_channels: 1,
            sample_width: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PhonemeType;

    fn voice_with(config: ModelConfig, speakers: HashMap<i64, String>) -> Voice {
        Voice {
            config,
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            speakers,
            engines: PhonemeEngines::default(),
        }
    }

    fn multi_speaker_config(num_speakers: u32) -> ModelConfig {
        ModelConfig {
            num_speakers,
            ..Default::default()
        }
    }

    #[test]
    fn setting_a_synthesis_config_updates_scales_and_accepts_a_known_speaker() {
        let voice = voice_with(
            ModelConfig::default(),
            HashMap::from([(5, "narrator".to_string())]),
        );
        let requested = PiperSynthesisConfig {
            speaker: Some(5),
            noise_scale: 0.5,
            length_scale: 1.2,
            noise_w: 0.9,
        };
        voice.set_synthesis_config(&requested).unwrap();
        let current = voice.synthesis_config();
        assert_eq!(current.speaker, Some(5));
        assert_eq!(current.length_scale, 1.2);
    }

    #[test]
    fn setting_a_synthesis_config_errors_for_an_unknown_speaker_id() {
        let voice = voice_with(ModelConfig::default(), HashMap::new());
        let requested = PiperSynthesisConfig {
            speaker: Some(99),
            ..Default::default()
        };
        let result = voice.set_synthesis_config(&requested);
        assert!(matches!(result, Err(DengjenError::InvalidConfiguration(_))));
    }

    #[test]
    fn a_rejected_synthesis_config_leaves_the_current_one_untouched() {
        let voice = voice_with(ModelConfig::default(), HashMap::new());
        let requested = PiperSynthesisConfig {
            speaker: Some(99),
            noise_scale: 0.5,
            length_scale: 1.2,
            noise_w: 0.9,
        };
        let result = voice.set_synthesis_config(&requested);
        assert!(matches!(result, Err(DengjenError::InvalidConfiguration(_))));
        let current = voice.synthesis_config();
        let untouched = PiperSynthesisConfig::default();
        assert_eq!(current.length_scale, untouched.length_scale);
        assert_eq!(current.noise_scale, untouched.noise_scale);
        assert_eq!(current.noise_w, untouched.noise_w);
        assert_eq!(current.speaker, None);
    }

    #[test]
    fn a_single_speaker_voice_with_an_empty_speaker_map_accepts_its_factory_config() {
        let voice = voice_with(multi_speaker_config(1), HashMap::new());
        let factory = voice.factory_synthesis_config();
        assert_eq!(factory.speaker, None);
        assert!(voice.set_synthesis_config(&factory).is_ok());
    }

    #[test]
    fn a_multi_speaker_voice_keeps_a_default_speaker_in_its_factory_config() {
        let speakers = HashMap::from([(0, "a".into()), (1, "b".into())]);
        let voice = voice_with(multi_speaker_config(2), speakers);
        assert_eq!(voice.factory_synthesis_config().speaker, Some(0));
    }

    #[test]
    fn phonemize_passes_through_unchanged_for_text_phoneme_type() {
        let config = ModelConfig {
            phoneme_type: Some(PhonemeType::Text),
            ..Default::default()
        };
        let result = voice_with(config, HashMap::new())
            .phonemize("hello")
            .unwrap();
        assert_eq!(result.to_vec(), vec!["hello".to_string()]);
    }

    #[cfg(not(feature = "espeak"))]
    #[test]
    fn phonemize_errors_when_espeak_feature_is_disabled() {
        let config = ModelConfig {
            phoneme_type: Some(PhonemeType::Espeak),
            ..Default::default()
        };
        let result = voice_with(config, HashMap::new()).phonemize("hello");
        assert!(matches!(result, Err(DengjenError::PhonemizationError(_))));
    }

    #[cfg(feature = "espeak")]
    #[test]
    fn phonemize_wraps_the_full_espeak_init_error_message() {
        std::env::set_var(
            "DENGJEN_ESPEAKNG_DATA_DIRECTORY",
            "/nonexistent/dengjen-test-guaranteed-missing-espeak-ng-data",
        );

        let result = voice_with(ModelConfig::default(), HashMap::new()).phonemize("hello");
        let msg = match result {
            Err(DengjenError::PhonemizationError(msg)) => msg,
            Err(other) => panic!("expected a PhonemizationError, got {other:?}"),
            Ok(_) => panic!("expected a PhonemizationError, got Ok"),
        };
        assert!(
            msg.contains(dengjen_phonemizer::espeak::ESPEAKNG_INIT_FAILURE_MARKER),
            "wrapped message lost the inner espeak-ng error text: {msg:?}"
        );
    }
}
