//! Hebrew text to phonemes with a Nakdimon diacritizer model.

#[cfg(not(feature = "hebrew"))]
pub(super) use disabled::Hebrew;
#[cfg(feature = "hebrew")]
pub(super) use enabled::Hebrew;

#[cfg(feature = "hebrew")]
mod enabled {
    use crate::config::{ModelConfig, PhonemeType};
    use dengjen_hebrew_phonemizer::NakdimonEngine;
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::path::{Path, PathBuf};

    #[derive(Default)]
    pub(crate) struct Hebrew(Option<NakdimonEngine>);

    impl Hebrew {
        pub(crate) fn load(config: &ModelConfig, config_path: &Path) -> DengjenResult<Self> {
            if config.phoneme_type != Some(PhonemeType::Hebrew) {
                return Ok(Self(None));
            }
            let Some(model_path) = config.hebrew_model_path.as_ref() else {
                return Err(DengjenError::InvalidConfiguration(
                    "This voice's phoneme_type is `hebrew` but no Nakdimon model path was configured"
                        .to_string(),
                ));
            };

            let resolved_model_path = resolve_hebrew_model_path(config_path, model_path)?;
            dengjen_hebrew_phonemizer::create_nakdimon_engine(&resolved_model_path)
                .map(|engine| Self(Some(engine)))
        }

        pub(crate) fn phonemize(&self, text: &str) -> DengjenResult<Phonemes> {
            match &self.0 {
                Some(engine) => dengjen_hebrew_phonemizer::text_to_hebrew_phonemes(engine, text),
                None => Err(DengjenError::PhonemizationError(
                    "This voice's phoneme_type is `hebrew` but no Hebrew engine was initialized"
                        .to_string(),
                )),
            }
        }
    }

    fn resolve_hebrew_model_path(config_path: &Path, model_path: &Path) -> DengjenResult<PathBuf> {
        let relative = model_path.to_str().ok_or_else(|| {
            DengjenError::InvalidConfiguration("`hebrew_model_path` is not valid UTF-8".to_string())
        })?;
        let voice_directory = config_path.parent().unwrap_or_else(|| Path::new(""));
        dengjen_tts_core::resolve_within(voice_directory, "hebrew_model_path", relative)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn hebrew_model_path_is_resolved_relative_to_the_config_file() {
            let config_path = Path::new("voices/he-IL/voice.onnx.json");
            let model_path = Path::new("nakdimon.onnx");

            assert_eq!(
                resolve_hebrew_model_path(config_path, model_path).unwrap(),
                Path::new("voices/he-IL/nakdimon.onnx")
            );
        }

        #[test]
        fn hebrew_model_path_cannot_leave_the_voice_directory() {
            let config_path = Path::new("voices/he-IL/voice.onnx.json");

            for escaping in [
                "/etc/nakdimon.onnx",
                "../other/nakdimon.onnx",
                "a/../../x.onnx",
            ] {
                let error =
                    resolve_hebrew_model_path(config_path, Path::new(escaping)).unwrap_err();
                assert!(
                    matches!(&error, DengjenError::InvalidConfiguration(msg) if msg.contains("hebrew_model_path")),
                    "{escaping}: {error:?}"
                );
            }
        }
    }
}

#[cfg(not(feature = "hebrew"))]
mod disabled {
    use crate::config::ModelConfig;
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::path::Path;

    #[derive(Default)]
    pub(crate) struct Hebrew;

    impl Hebrew {
        pub(crate) fn load(_config: &ModelConfig, _config_path: &Path) -> DengjenResult<Self> {
            Ok(Self)
        }

        pub(crate) fn phonemize(&self, _text: &str) -> DengjenResult<Phonemes> {
            Err(DengjenError::PhonemizationError(
                "Phonemization for phoneme_type `Hebrew` requires the `hebrew` feature".to_string(),
            ))
        }
    }
}
