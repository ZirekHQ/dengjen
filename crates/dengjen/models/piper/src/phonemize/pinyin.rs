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

            let resolved_model_dir = config_path.with_file_name(model_dir);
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
