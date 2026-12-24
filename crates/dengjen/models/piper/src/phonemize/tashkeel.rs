//! Adds the short vowel marks to Arabic text before eSpeak reads it.

#[cfg(not(feature = "tashkeel"))]
pub(super) use disabled::Tashkeel;
#[cfg(feature = "tashkeel")]
pub(super) use enabled::Tashkeel;

#[cfg(feature = "tashkeel")]
mod enabled {
    use super::super::should_diacritize;
    use crate::config::ModelConfig;
    use dengjen_tashkeel::{do_tashkeel, DynamicInferenceEngine};
    use dengjen_tts_core::{DengjenError, DengjenResult};
    use std::borrow::Cow;

    #[derive(Default)]
    pub(crate) struct Tashkeel(Option<DynamicInferenceEngine>);

    impl Tashkeel {
        pub(crate) fn load(config: &ModelConfig) -> DengjenResult<Self> {
            if !should_diacritize(&config.espeak.voice) {
                return Ok(Self(None));
            }
            share_ort_environment()?;
            dengjen_tashkeel::create_inference_engine(None)
                .map(|engine| Self(Some(engine)))
                .map_err(|msg| {
                    DengjenError::InferenceError(format!(
                        "Failed to create inference engine for libtashkeel. {msg}"
                    ))
                })
        }

        pub(crate) fn diacritize<'a>(
            &self,
            voice: &str,
            text: &'a str,
        ) -> DengjenResult<Cow<'a, str>> {
            if !should_diacritize(voice) {
                return Ok(Cow::Borrowed(text));
            }
            let engine = self.0.as_ref().ok_or_else(|| {
                DengjenError::PhonemizationError(
                    "tashkeel engine missing for a voice that needs diacritization".to_string(),
                )
            })?;
            do_tashkeel(engine, text, None, false)
                .map(Cow::Owned)
                .map_err(|msg| {
                    DengjenError::InferenceError(format!(
                        "Failed to diacritize text using libtashkeel. {msg}"
                    ))
                })
        }
    }

    fn share_ort_environment() -> DengjenResult<()> {
        static SHARED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
        SHARED
            .get_or_init(|| {
                let environment = dengjen_tts_core::environment().map_err(|e| e.to_string())?;
                dengjen_tashkeel::install_environment(environment.clone())
                    .map_err(|e| e.to_string())
            })
            .clone()
            .map_err(DengjenError::InferenceError)
    }
}

#[cfg(not(feature = "tashkeel"))]
mod disabled {
    use crate::config::ModelConfig;
    use dengjen_tts_core::DengjenResult;
    use std::borrow::Cow;

    #[derive(Default)]
    pub(crate) struct Tashkeel;

    impl Tashkeel {
        pub(crate) fn load(_config: &ModelConfig) -> DengjenResult<Self> {
            Ok(Self)
        }

        pub(crate) fn diacritize<'a>(
            &self,
            _voice: &str,
            text: &'a str,
        ) -> DengjenResult<Cow<'a, str>> {
            Ok(Cow::Borrowed(text))
        }
    }
}
