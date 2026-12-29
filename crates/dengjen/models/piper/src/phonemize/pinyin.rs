//! Mandarin text to pinyin phonemes, with models from the voice folder.

#[cfg(not(feature = "pinyin"))]
pub(super) use disabled::Pinyin;
#[cfg(feature = "pinyin")]
pub(super) use enabled::Pinyin;

#[cfg(feature = "pinyin")]
mod enabled {
    use crate::config::{ModelConfig, PhonemeType};
    use dengjen_pinyin_phonemizer::PinyinEngine;
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::path::Path;

    #[derive(Default)]
    pub(crate) struct Pinyin(Option<PinyinEngine>);

    impl Pinyin {
        pub(crate) fn load(config: &ModelConfig, config_path: &Path) -> DengjenResult<Self> {
            let effective = config.effective_phoneme_type();
            if !matches!(effective, PhonemeType::Pinyin | PhonemeType::Multilingual) {
                return Ok(Self(None));
            }
            let Some(model_dir) = config.pinyin_model_dir.as_ref() else {
                if effective == PhonemeType::Multilingual {
                    return Ok(Self(None));
                }
                return Err(DengjenError::InvalidConfiguration(
                    "This voice's phoneme_type is `pinyin` but no g2pW model directory was configured"
                        .to_string(),
                ));
            };

            let relative = model_dir.to_str().ok_or_else(|| {
                DengjenError::InvalidConfiguration(
                    "`pinyin_model_dir` is not valid UTF-8".to_string(),
                )
            })?;
            let voice_directory = config_path.parent().unwrap_or_else(|| Path::new(""));
            let resolved_model_dir =
                dengjen_tts_core::resolve_within(voice_directory, "pinyin_model_dir", relative)?;
            dengjen_pinyin_phonemizer::create_pinyin_engine(&resolved_model_dir)
                .map(|engine| Self(Some(engine)))
        }

        pub(crate) fn phonemize(&self, text: &str) -> DengjenResult<Phonemes> {
            match &self.0 {
                Some(engine) => dengjen_pinyin_phonemizer::text_to_pinyin_phonemes(engine, text),
                None => Err(DengjenError::PhonemizationError(
                    "This voice's phoneme_type is `pinyin` but no pinyin engine was initialized"
                        .to_string(),
                )),
            }
        }

        pub(crate) fn phonemize_tokens(
            &self,
            text: &str,
        ) -> DengjenResult<Vec<Vec<dengjen_pinyin_phonemizer::PinyinToken>>> {
            match &self.0 {
                Some(engine) => dengjen_pinyin_phonemizer::text_to_pinyin_tokens(engine, text),
                None => Err(DengjenError::PhonemizationError(
                    "Chinese phonemization for phoneme_type `Multilingual` requires `pinyin_model_dir` to point at a g2pW model directory"
                        .to_string(),
                )),
            }
        }
    }
}

#[cfg(all(test, feature = "pinyin"))]
mod tests {
    use super::Pinyin;
    use crate::config::ModelConfig;
    use dengjen_tts_core::DengjenError;
    use std::path::Path;

    fn config(model_dir: &str) -> ModelConfig {
        serde_json::from_value(serde_json::json!({
            "audio": {"sample_rate": 22050},
            "num_speakers": 1,
            "speaker_id_map": {},
            "espeak": {"voice": "en-us"},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "num_symbols": 256,
            "phoneme_map": {},
            "phoneme_id_map": {},
            "phoneme_type": "pinyin",
            "pinyin_model_dir": model_dir
        }))
        .unwrap()
    }

    #[test]
    fn a_model_dir_outside_the_voice_directory_is_rejected() {
        for value in ["/models/g2pw", "../g2pw"] {
            let error = Pinyin::load(&config(value), Path::new("voice/config.json"))
                .err()
                .unwrap();
            assert!(
                matches!(&error, DengjenError::InvalidConfiguration(m) if m.contains("pinyin_model_dir")),
                "{value}: {error}"
            );
        }
    }

    #[test]
    fn a_model_dir_inside_the_voice_directory_is_opened() {
        let error = Pinyin::load(&config("g2pw"), Path::new("voice/config.json"))
            .err()
            .unwrap();
        let first_table = Path::new("voice").join("g2pw").join("MONOPHONIC_CHARS.txt");
        assert!(
            matches!(&error, DengjenError::PhonemizationError(m) if m.contains(&first_table.display().to_string())),
            "{error}"
        );
    }
}

#[cfg(not(feature = "pinyin"))]
mod disabled {
    use crate::config::ModelConfig;
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::path::Path;

    #[derive(Default)]
    pub(crate) struct Pinyin;

    impl Pinyin {
        pub(crate) fn load(_config: &ModelConfig, _config_path: &Path) -> DengjenResult<Self> {
            Ok(Self)
        }

        pub(crate) fn phonemize(&self, _text: &str) -> DengjenResult<Phonemes> {
            Err(DengjenError::PhonemizationError(
                "Phonemization for phoneme_type `Pinyin` requires the `pinyin` feature".to_string(),
            ))
        }
    }
}
