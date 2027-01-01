//! `LoadVoice`: path vetting, one load per voice key, and load errors without internal detail.

use super::run_blocking;
use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::log_text::escaped;
use crate::service::{voice_key_of, DengjenGrpcService};
use crate::voice_roots::{vetted_config, VettedConfig, VoiceRoots};
use dengjen_tts_core::DengjenModel;
use dengjen_voice_loader::load_voice_from_config;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl DengjenGrpcService {
    /// Loads the voice at `config_path`, or returns the already loaded one with the same key.
    pub(crate) async fn load(&self, config_path: PathBuf) -> GrpcResult<grpc::VoiceDescriptor> {
        let (voice_key, vetted) = {
            let (path, roots) = (config_path.clone(), self.voice_roots.clone());
            run_blocking(move || resolve_voice(&roots, &path))
                .await
                .map_err(|error| hide_load_detail(&config_path, error))?
        };
        if let Some(descriptor) = self.loaded_descriptor(&voice_key) {
            return descriptor;
        }
        let permit = self.admission.synthesis_permit()?;
        let model = run_blocking(move || {
            let _permit = permit;
            load_vetted(&vetted)
        })
        .await
        .map_err(|error| hide_load_detail(&config_path, error))?;
        log::info!(
            "Loaded Vits voice from: `{}`. Voice key: {voice_key}",
            escaped(config_path.display())
        );
        self.register(voice_key, model)
    }
}

/// Returns the voice key and the vetted config. Callers load the vetted config, not
/// `config_path`.
fn resolve_voice(roots: &VoiceRoots, config_path: &Path) -> GrpcResult<(String, VettedConfig)> {
    let vetted = vetted_config(config_path, roots).map_err(|reason| {
        GrpcError::VoiceNotFound(format!(
            "Config file `{}` was refused: {reason}",
            config_path.display()
        ))
    })?;
    Ok((voice_key_of(&vetted.path), vetted))
}

fn load_vetted(vetted: &VettedConfig) -> GrpcResult<Arc<dyn DengjenModel + Send + Sync>> {
    Ok(load_voice_from_config(
        &vetted.folder,
        &vetted.name,
        &vetted.contents,
    )?)
}

/// Logs the cause. A missing, refused, unreadable, invalid or failing config becomes one fixed
/// `NOT_FOUND`; other errors, such as a full server, pass through.
fn hide_load_detail(config_path: &Path, error: GrpcError) -> GrpcError {
    log::warn!(
        "LoadVoice failed for `{}`: {}",
        escaped(config_path.display()),
        escaped(&error)
    );
    match error {
        GrpcError::VoiceNotFound(_) | GrpcError::Engine(_) => {
            GrpcError::VoiceNotFound("The voice could not be loaded".to_owned())
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voices directory whose folder `voice` holds `voice.onnx.json` with `config`.
    fn voices_with(config: &str) -> (tempfile::TempDir, VoiceRoots, PathBuf) {
        let voices = tempfile::tempdir().unwrap();
        let config_path = voices.path().join("voice").join("voice.onnx.json");
        std::fs::create_dir(voices.path().join("voice")).unwrap();
        std::fs::write(&config_path, config).unwrap();
        let roots = VoiceRoots::default().or_managed(Some(voices.path().to_path_buf()));
        (voices, roots, config_path)
    }

    fn load_error(vetted: &VettedConfig) -> String {
        load_vetted(vetted).err().unwrap().to_string()
    }

    #[test]
    fn a_config_replaced_after_the_check_is_not_loaded() {
        let (_voices, roots, config_path) = voices_with(r#"{"model_type": "checked"}"#);
        let (_, vetted) = resolve_voice(&roots, &config_path).unwrap();

        std::fs::write(&config_path, r#"{"model_type": "replaced"}"#).unwrap();

        let error = load_error(&vetted);
        assert!(error.contains("`checked`"), "{error}");
    }

    #[cfg(any(unix, windows))]
    mod swapped_voice_folder {
        use super::*;
        use crate::test_links::link_folder;

        const PIPER: &str = r#"{"audio": {"sample_rate": 22050}, "num_speakers": 1,
            "speaker_id_map": {}, "espeak": {"voice": "en-us"},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "num_symbols": 256, "phoneme_map": {}, "phoneme_id_map": {}}"#;
        const KOKORO: &str = r#"{"model_type": "kokoro", "model_path": "voice.onnx",
            "voices_dir": "voices", "vocab_path": "vocab.json", "sample_rate": 24000,
            "voices": ["af"]}"#;
        const MELOTTS: &str = r#"{"model_type": "melotts", "audio": {"sample_rate": 44100},
            "phonemizer": {"type": "espeak", "voice": "en-us"}, "phone_id_map": {"_": [0]},
            "inference": {"noise_scale": 0.6, "length_scale": 1.0, "noise_scale_w": 0.8},
            "model_path": "voice.onnx"}"#;

        /// The load error after the checked voice folder became a link to a folder outside the
        /// voices directory. That folder has every file the config names.
        fn error_after_the_swap(config: &str) -> String {
            let (voices, roots, config_path) = voices_with(config);
            let (_, vetted) = resolve_voice(&roots, &config_path).unwrap();
            let outside = tempfile::tempdir().unwrap();
            std::fs::create_dir(outside.path().join("voices")).unwrap();
            for (name, contents) in [("voice.onnx", "outside"), ("vocab.json", r#"{"a": 1}"#)] {
                std::fs::write(outside.path().join(name), contents).unwrap();
            }
            std::fs::write(outside.path().join("voices/af.bin"), [0; 1024]).unwrap();
            let folder = voices.path().join("voice");
            std::fs::rename(&folder, voices.path().join("checked")).unwrap();
            link_folder(outside.path(), &folder);
            load_error(&vetted)
        }

        #[test]
        fn is_not_read_through_by_piper() {
            let error = error_after_the_swap(PIPER);
            assert!(error.contains(ESCAPES), "{error}");
        }

        #[test]
        fn is_not_read_through_by_kokoro() {
            let error = error_after_the_swap(KOKORO);
            assert!(error.contains(ESCAPES), "{error}");
        }

        #[test]
        fn is_not_read_through_by_melotts() {
            let error = error_after_the_swap(MELOTTS);
            assert!(error.contains(ESCAPES), "{error}");
        }

        const ESCAPES: &str = "inside the voice directory";
    }
}
