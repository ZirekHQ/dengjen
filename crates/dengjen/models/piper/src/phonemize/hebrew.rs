//! Hebrew text to phonemes with a Nakdimon diacritizer model.

#[cfg(not(feature = "hebrew"))]
pub(super) use disabled::Hebrew;
#[cfg(feature = "hebrew")]
pub(super) use enabled::Hebrew;

#[cfg(feature = "hebrew")]
mod enabled {
    use crate::config::{ModelConfig, PhonemeType};
    use dengjen_hebrew_phonemizer::NakdimonEngine;
    use dengjen_tts_core::{
        resolve_within, subfolder_within, ConfinedFolder, DengjenError, DengjenResult, Phonemes,
    };
    use std::ffi::OsStr;
    use std::path::Path;

    const FIELD: &str = "hebrew_model_path";

    #[derive(Default)]
    pub(crate) struct Hebrew(Option<NakdimonEngine>);

    impl Hebrew {
        pub(crate) fn load(config: &ModelConfig, folder: &ConfinedFolder) -> DengjenResult<Self> {
            if config.phoneme_type != Some(PhonemeType::Hebrew) {
                return Ok(Self(None));
            }
            let Some(model_path) = config.hebrew_model_path.as_ref() else {
                return Err(DengjenError::InvalidConfiguration(
                    "This voice's phoneme_type is `hebrew` but no Nakdimon model path was configured"
                        .to_string(),
                ));
            };

            let (model_folder, name) = locate_hebrew_model(folder, model_path)?;
            dengjen_hebrew_phonemizer::create_nakdimon_engine_in(&model_folder, name)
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

    /// The folder that holds the model, which the model must not leave, and the model's file name.
    fn locate_hebrew_model<'a>(
        folder: &ConfinedFolder,
        model_path: &'a Path,
    ) -> DengjenResult<(ConfinedFolder, &'a str)> {
        let relative = model_path
            .to_str()
            .ok_or_else(|| refused("is not valid UTF-8"))?;
        resolve_within(&folder.path(), FIELD, relative)?;
        let name = model_path.file_name().and_then(OsStr::to_str);
        let name = name.ok_or_else(|| refused("does not name a file"))?;
        let parent = model_path.parent().and_then(Path::to_str);
        let model_folder = match parent.filter(|parent| !parent.is_empty()) {
            Some(parent) => subfolder_within(folder, FIELD, parent)?,
            None => folder.clone(),
        };
        Ok((model_folder, name))
    }

    fn refused(reason: &str) -> DengjenError {
        DengjenError::InvalidConfiguration(format!("`{FIELD}` {reason}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn hebrew_model_path_is_resolved_relative_to_the_config_file() {
            let voice = ConfinedFolder::new("voices/he-IL");

            for model_path in ["nakdimon.onnx", "hebrew/nakdimon.onnx"] {
                let (folder, name) = locate_hebrew_model(&voice, Path::new(model_path)).unwrap();
                assert_eq!(
                    folder.path().join(name),
                    Path::new("voices/he-IL").join(model_path)
                );
            }
        }

        #[test]
        fn hebrew_model_path_cannot_leave_the_voice_directory() {
            let voice = ConfinedFolder::new("voices/he-IL");

            for escaping in [
                "/etc/nakdimon.onnx",
                "../other/nakdimon.onnx",
                "a/../../x.onnx",
            ] {
                let error = locate_hebrew_model(&voice, Path::new(escaping)).unwrap_err();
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
    use dengjen_tts_core::{ConfinedFolder, DengjenError, DengjenResult, Phonemes};

    #[derive(Default)]
    pub(crate) struct Hebrew;

    impl Hebrew {
        pub(crate) fn load(_config: &ModelConfig, _folder: &ConfinedFolder) -> DengjenResult<Self> {
            Ok(Self)
        }

        pub(crate) fn phonemize(&self, _text: &str) -> DengjenResult<Phonemes> {
            Err(DengjenError::PhonemizationError(
                "Phonemization for phoneme_type `Hebrew` requires the `hebrew` feature".to_string(),
            ))
        }
    }
}
