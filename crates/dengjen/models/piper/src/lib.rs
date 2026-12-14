#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

#[cfg(feature = "espeak")]
use dengjen_espeak_phonemizer::text_to_phonemes;
use dengjen_tts_core::{
    write_ignoring_poison, AudioInfo, DengjenError, DengjenModel, DengjenResult, Phonemes,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, RwLock};

mod config;
mod inference;
mod phonemize;
mod streaming;
pub mod synth_config;

use config::{
    encode_between, encode_multilingual, encode_openjtalk, ends_pinyin_group, load_model_config,
    resolve_default_speaker_id, resolve_multilingual_language, MultilingualLanguage,
};
pub use config::{
    map_phonemes_to_ids, AudioConfig, ESpeakConfig, InferenceConfig, Language, ModelConfig,
    PhonemeType,
};
pub use inference::VitsModel;
use phonemize::{phonemize_dispatch, PhonemeEngines};
pub use streaming::VitsStreamingModel;
pub use synth_config::PiperSynthesisConfig;

const PAD: &str = "_";
const BOS: &str = "^";
const EOS: &str = "$";

#[tracing::instrument(skip_all, fields(config_path = %config_path.display()), err)]
pub fn from_config_path(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let (config, synth_config) = load_model_config(config_path)?;

    if config.streaming.unwrap_or_default() {
        let encoder_path = config_path.with_file_name("encoder.onnx");
        let decoder_path = config_path.with_file_name("decoder.onnx");
        let model = VitsStreamingModel::from_config(
            config,
            synth_config,
            config_path,
            &encoder_path,
            &decoder_path,
        )?;
        return Ok(Arc::new(model));
    }

    let Some(stem) = config_path.file_stem() else {
        return Err(DengjenError::InvalidConfiguration(format!(
            "Invalid config filename format `{}`",
            config_path.display()
        )));
    };
    let onnx_path = config_path.with_file_name(stem);
    let model = VitsModel::from_config(config, synth_config, config_path, &onnx_path)?;
    Ok(Arc::new(model))
}

trait VitsModelCommons {
    fn get_synth_config(&self) -> &RwLock<PiperSynthesisConfig>;
    fn get_config(&self) -> &ModelConfig;
    fn get_speaker_map(&self) -> &HashMap<i64, String>;
    fn get_engines(&self) -> &PhonemeEngines;

    fn get_meta_ids(&self) -> DengjenResult<(i64, i64, i64)> {
        let phoneme_id_map = &self.get_config().phoneme_id_map;
        let first_id = |token: &str| {
            phoneme_id_map
                .get(token)
                .and_then(|ids| ids.first().copied())
                .ok_or_else(|| {
                    DengjenError::InvalidConfiguration(format!(
                        "Voice config's `phoneme_id_map` has no id for the required token `{token}`"
                    ))
                })
        };
        Ok((first_id(PAD)?, first_id(BOS)?, first_id(EOS)?))
    }

    fn language(&self) -> Option<String> {
        let config = self.get_config();
        if config.effective_phoneme_type() == PhonemeType::Multilingual {
            if let Ok(primary) = resolve_multilingual_language(config) {
                if let Some(lang) = config
                    .language
                    .as_ref()
                    .filter(|l| MultilingualLanguage::from_tag(&l.code) == Some(primary))
                {
                    return Some(lang.code.clone());
                }
                return Some(primary.as_code().to_string());
            }
        }
        match &config.language {
            Some(lang) => Some(lang.code.clone()),
            None => Some(config.espeak.voice.clone()),
        }
    }

    fn get_properties(&self) -> HashMap<String, String> {
        let quality = self
            .get_config()
            .audio
            .quality
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        HashMap::from([("quality".to_string(), quality)])
    }

    fn factory_synthesis_config(&self) -> PiperSynthesisConfig {
        let config = self.get_config();
        let speaker = (config.num_speakers > 1).then(|| resolve_default_speaker_id(config));
        PiperSynthesisConfig {
            speaker,
            length_scale: config.inference.length_scale,
            noise_scale: config.inference.noise_scale,
            noise_w: config.inference.noise_w,
        }
    }

    fn _do_set_default_synth_config(&self, new_config: &PiperSynthesisConfig) -> DengjenResult<()> {
        if let Some(sid) = new_config.speaker {
            if !self.get_speaker_map().contains_key(&sid) {
                return Err(DengjenError::InvalidConfiguration(format!(
                    "No speaker was found with the given id `{}`",
                    sid
                )));
            }
        }
        let mut synth_config = write_ignoring_poison(self.get_synth_config());
        synth_config.length_scale = new_config.length_scale;
        synth_config.noise_scale = new_config.noise_scale;
        synth_config.noise_w = new_config.noise_w;
        if let Some(sid) = new_config.speaker {
            synth_config.speaker = Some(sid);
        }
        Ok(())
    }

    fn phonemes_to_input_ids(
        &self,
        phonemes: &str,
        pad_id: i64,
        bos_id: i64,
        eos_id: i64,
    ) -> Vec<i64> {
        let config = self.get_config();
        let effective = config.effective_phoneme_type();
        match effective {
            PhonemeType::Openjtalk => {
                return encode_openjtalk(&config.phoneme_id_map, phonemes, bos_id, eos_id);
            }
            PhonemeType::Multilingual => {
                return encode_multilingual(
                    &config.phoneme_id_map,
                    phonemes,
                    pad_id,
                    bos_id,
                    eos_id,
                );
            }
            _ => {}
        }
        // Upstream Piper's pinyin layout has no PAD after BOS and pads whole syllables.
        let (prefix, pads_after): (&[i64], fn(&str) -> bool) = match effective {
            PhonemeType::Pinyin => (&[bos_id], ends_pinyin_group),
            _ => (&[bos_id, pad_id], |_| true),
        };
        encode_between(
            prefix,
            &config.phoneme_id_map,
            phonemes,
            pad_id,
            eos_id,
            pads_after,
        )
    }
    #[cfg(feature = "espeak")]
    fn do_phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        let config = self.get_config();
        if let Some(handled) = phonemize_dispatch(
            config.effective_phoneme_type(),
            text,
            &config.phoneme_id_map,
            self.get_engines(),
        ) {
            return handled;
        }
        let voice = &config.espeak.voice;
        let source = self.get_engines().diacritize(voice, text)?;

        text_to_phonemes(&source, voice, None, true, false)
            .map(Phonemes::from)
            .map_err(|e| {
                DengjenError::PhonemizationError(format!(
                    "Failed to phonemize given text using espeak-ng. Error: {e}"
                ))
            })
    }
    #[cfg(not(feature = "espeak"))]
    fn do_phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        let config = self.get_config();
        phonemize_dispatch(
            config.effective_phoneme_type(),
            text,
            &config.phoneme_id_map,
            self.get_engines(),
        )
        .unwrap_or_else(|| {
            Err(DengjenError::PhonemizationError(
                "This voice requires espeak-based phonemization, but the `espeak` feature (GPL-3.0-or-later, via espeak-ng) is disabled".to_string(),
            ))
        })
    }
    fn get_audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: self.get_config().audio.sample_rate as usize,
            num_channels: 1,
            sample_width: 2,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestVitsCommons {
        synth_config: RwLock<PiperSynthesisConfig>,
        config: ModelConfig,
        speaker_map: HashMap<i64, String>,
    }

    impl VitsModelCommons for TestVitsCommons {
        fn get_synth_config(&self) -> &RwLock<PiperSynthesisConfig> {
            &self.synth_config
        }
        fn get_config(&self) -> &ModelConfig {
            &self.config
        }
        fn get_speaker_map(&self) -> &HashMap<i64, String> {
            &self.speaker_map
        }
        fn get_engines(&self) -> &PhonemeEngines {
            static NO_ENGINES: std::sync::LazyLock<PhonemeEngines> =
                std::sync::LazyLock::new(PhonemeEngines::default);
            &NO_ENGINES
        }
    }

    #[test]
    fn get_meta_ids_reads_bos_pad_eos_from_phoneme_id_map() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                phoneme_id_map: HashMap::from([
                    (PAD.to_string(), vec![3]),
                    (BOS.to_string(), vec![1]),
                    (EOS.to_string(), vec![2]),
                ]),
                ..Default::default()
            },
            speaker_map: HashMap::new(),
        };
        assert_eq!(commons.get_meta_ids().unwrap(), (3, 1, 2));
    }

    #[test]
    fn get_meta_ids_errors_when_a_required_token_is_missing() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                phoneme_id_map: HashMap::from([
                    (BOS.to_string(), vec![1]),
                    (EOS.to_string(), vec![2]),
                ]),
                ..Default::default()
            },
            speaker_map: HashMap::new(),
        };
        assert!(matches!(
            commons.get_meta_ids(),
            Err(DengjenError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn get_meta_ids_errors_when_a_required_token_maps_to_an_empty_id_list() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                phoneme_id_map: HashMap::from([
                    (PAD.to_string(), vec![]),
                    (BOS.to_string(), vec![1]),
                    (EOS.to_string(), vec![2]),
                ]),
                ..Default::default()
            },
            speaker_map: HashMap::new(),
        };
        assert!(matches!(
            commons.get_meta_ids(),
            Err(DengjenError::InvalidConfiguration(_))
        ));
    }

    fn input_ids_for(phoneme_type: PhonemeType) -> Vec<i64> {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                phoneme_type: Some(phoneme_type),
                phoneme_id_map: HashMap::from([("a".to_string(), vec![4])]),
                ..Default::default()
            },
            speaker_map: HashMap::new(),
        };
        commons.phonemes_to_input_ids("a", 3, 1, 2)
    }

    #[test]
    fn input_ids_pad_after_bos_for_every_non_pinyin_phoneme_type() {
        for phoneme_type in [
            PhonemeType::Espeak,
            PhonemeType::Text,
            PhonemeType::Hebrew,
            PhonemeType::Kurmanji,
        ] {
            assert_eq!(
                input_ids_for(phoneme_type),
                vec![1, 3, 4, 3, 2],
                "{phoneme_type:?}"
            );
        }
    }

    #[test]
    fn pinyin_input_ids_pad_only_after_tones_and_pauses() {
        let config = ModelConfig {
            phoneme_type: Some(PhonemeType::Pinyin),
            phoneme_id_map: ["n", "i", "3", "\u{FF0C}", " "]
                .iter()
                .zip(4..)
                .map(|(key, id)| (key.to_string(), vec![id]))
                .collect(),
            ..Default::default()
        };
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config,
            speaker_map: HashMap::new(),
        };
        assert_eq!(
            commons.phonemes_to_input_ids("ni3\u{FF0C} ni3", 3, 1, 2),
            vec![1, 4, 5, 6, 3, 7, 3, 8, 3, 4, 5, 6, 3, 2]
        );
    }

    #[test]
    fn input_ids_have_no_pad_after_bos_for_pinyin() {
        assert_eq!(input_ids_for(PhonemeType::Pinyin), vec![1, 4, 2]);
    }

    #[test]
    fn input_ids_omit_inter_phoneme_pad_for_openjtalk() {
        assert_eq!(input_ids_for(PhonemeType::Openjtalk), vec![1, 4, 2]);
    }

    #[test]
    fn input_ids_insert_inter_phoneme_pad_for_multilingual() {
        assert_eq!(
            input_ids_for(PhonemeType::Multilingual),
            vec![1, 3, 4, 3, 2]
        );
    }

    #[test]
    fn public_models_preserve_send_and_sync_auto_traits() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<VitsModel>();
        assert_send_sync::<VitsStreamingModel>();
    }

    // `dengjen-tashkeel`'s `Box<dyn InferenceEngine>` is `!UnwindSafe`; without it, every other
    // phonemizer engine (including `jpreprocess` under `japanese`) keeps the public models `UnwindSafe`.
    #[cfg(not(all(feature = "espeak", feature = "tashkeel")))]
    #[test]
    fn public_models_stay_unwind_safe_without_tashkeel_dyn_engine() {
        fn assert_unwind_safe<T: std::panic::UnwindSafe>() {}
        assert_unwind_safe::<VitsModel>();
        assert_unwind_safe::<VitsStreamingModel>();
    }

    #[test]
    fn do_set_default_synth_config_updates_scales_and_accepts_a_known_speaker() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig::default(),
            speaker_map: HashMap::from([(5, "narrator".to_string())]),
        };
        let new_config = PiperSynthesisConfig {
            speaker: Some(5),
            noise_scale: 0.5,
            length_scale: 1.2,
            noise_w: 0.9,
        };
        commons._do_set_default_synth_config(&new_config).unwrap();
        let synth_config = commons.synth_config.read().unwrap();
        assert_eq!(synth_config.speaker, Some(5));
        assert_eq!(synth_config.length_scale, 1.2);
    }

    #[test]
    fn do_set_default_synth_config_errors_for_an_unknown_speaker_id() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig::default(),
            speaker_map: HashMap::new(),
        };
        let new_config = PiperSynthesisConfig {
            speaker: Some(99),
            ..Default::default()
        };
        let result = commons._do_set_default_synth_config(&new_config);
        assert!(matches!(result, Err(DengjenError::InvalidConfiguration(_))));
    }

    fn commons_with(num_speakers: u32, speaker_map: HashMap<i64, String>) -> TestVitsCommons {
        TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                num_speakers,
                ..Default::default()
            },
            speaker_map,
        }
    }

    #[test]
    fn a_single_speaker_voice_with_an_empty_speaker_map_accepts_its_factory_config() {
        let commons = commons_with(1, HashMap::new());
        let factory = commons.factory_synthesis_config();
        assert_eq!(factory.speaker, None);
        assert!(commons._do_set_default_synth_config(&factory).is_ok());
    }

    #[test]
    fn a_multi_speaker_voice_keeps_a_default_speaker_in_its_factory_config() {
        let commons = commons_with(2, HashMap::from([(0, "a".into()), (1, "b".into())]));
        assert_eq!(commons.factory_synthesis_config().speaker, Some(0));
    }

    #[test]
    fn do_set_default_synth_config_leaves_the_config_untouched_when_the_speaker_id_is_unknown() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig::default(),
            speaker_map: HashMap::new(),
        };
        let new_config = PiperSynthesisConfig {
            speaker: Some(99),
            noise_scale: 0.5,
            length_scale: 1.2,
            noise_w: 0.9,
        };
        let result = commons._do_set_default_synth_config(&new_config);
        assert!(matches!(result, Err(DengjenError::InvalidConfiguration(_))));
        let synth_config = commons.synth_config.read().unwrap();
        let untouched = PiperSynthesisConfig::default();
        assert_eq!(synth_config.length_scale, untouched.length_scale);
        assert_eq!(synth_config.noise_scale, untouched.noise_scale);
        assert_eq!(synth_config.noise_w, untouched.noise_w);
        assert_eq!(synth_config.speaker, None);
    }

    #[test]
    fn do_phonemize_text_passes_through_unchanged_for_text_phoneme_type() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                phoneme_type: Some(PhonemeType::Text),
                ..Default::default()
            },
            speaker_map: HashMap::new(),
        };
        let result = commons.do_phonemize_text("hello").unwrap();
        assert_eq!(result.to_vec(), vec!["hello".to_string()]);
    }

    #[test]
    fn language_reports_resolved_primary_language_for_multilingual_voices() {
        let config: ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language_id_map": {"fr": 4},
                "piper_plus": {"language_id": 4},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        )
        .unwrap();
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config,
            speaker_map: HashMap::new(),
        };
        assert_eq!(commons.language(), Some("fr".to_string()));
    }

    #[cfg(not(feature = "espeak"))]
    #[test]
    fn do_phonemize_text_errors_when_espeak_feature_is_disabled() {
        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig {
                phoneme_type: Some(PhonemeType::Espeak),
                ..Default::default()
            },
            speaker_map: HashMap::new(),
        };
        let result = commons.do_phonemize_text("hello");
        assert!(matches!(result, Err(DengjenError::PhonemizationError(_))));
    }

    #[cfg(feature = "espeak")]
    #[test]
    fn do_phonemize_text_wraps_the_full_espeak_init_error_message() {
        std::env::set_var(
            "DENGJEN_ESPEAKNG_DATA_DIRECTORY",
            "/nonexistent/dengjen-test-guaranteed-missing-espeak-ng-data",
        );

        let commons = TestVitsCommons {
            synth_config: RwLock::new(PiperSynthesisConfig::default()),
            config: ModelConfig::default(),
            speaker_map: HashMap::new(),
        };
        let result = commons.do_phonemize_text("hello");
        let msg = match result {
            Err(DengjenError::PhonemizationError(msg)) => msg,
            Err(other) => panic!("expected a PhonemizationError, got {other:?}"),
            Ok(_) => panic!("expected a PhonemizationError, got Ok"),
        };
        assert!(
            msg.contains(dengjen_espeak_phonemizer::ESPEAKNG_INIT_FAILURE_MARKER),
            "wrapped message lost the inner espeak-ng error text: {msg:?}"
        );
    }
}
