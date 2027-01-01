use std::path::{Path, PathBuf};
use std::sync::Arc;

use dengjen_tts_core::{ConfinedFolder, DengjenModel, DengjenResult};
#[cfg(feature = "piper")]
use dengjen_voice_loader::load_piper_voice;
use dengjen_voice_loader::{load_voice, load_voice_from_config};

type Loaded = DengjenResult<Arc<dyn DengjenModel + Send + Sync>>;

fn config(contents: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, contents).unwrap();
    (dir, path)
}

fn error_of(result: Loaded) -> String {
    match result {
        Ok(_) => panic!("an incomplete config must not load"),
        Err(error) => error.to_string(),
    }
}

fn assert_reaches(model_type: &str, backend: fn(&Path) -> Loaded) {
    let (_dir, path) = config(&format!(r#"{{"model_type": "{model_type}"}}"#));
    assert_eq!(error_of(load_voice(&path)), error_of(backend(&path)));
}

#[cfg(not(all(feature = "piper", feature = "kokoro", feature = "melotts")))]
fn assert_unsupported(model_type: &str) {
    let (_dir, path) = config(&format!(r#"{{"model_type": "{model_type}"}}"#));
    let error = error_of(load_voice(&path));
    assert!(
        error.contains(&format!("unsupported model type `{model_type}`")),
        "{error}"
    );
}

#[cfg(feature = "piper")]
#[test]
fn a_piper_config_reaches_the_piper_backend() {
    assert_reaches("piper", dengjen_tts_piper::from_config_path);
}

#[cfg(feature = "kokoro")]
#[test]
fn a_kokoro_config_reaches_the_kokoro_backend() {
    assert_reaches("kokoro", dengjen_tts_kokoro::from_config_path);
}

#[cfg(feature = "melotts")]
#[test]
fn a_melotts_config_reaches_the_melotts_backend() {
    assert_reaches("melotts", dengjen_tts_melotts::from_config_path);
}

#[cfg(not(feature = "kokoro"))]
#[test]
fn a_kokoro_config_is_unsupported_without_the_feature() {
    assert_unsupported("kokoro");
}

#[cfg(not(feature = "melotts"))]
#[test]
fn a_melotts_config_is_unsupported_without_the_feature() {
    assert_unsupported("melotts");
}

#[cfg(feature = "piper")]
#[test]
fn the_piper_only_loader_reaches_the_piper_backend() {
    let (_dir, path) = config(r#"{"model_type": "piper"}"#);
    assert_eq!(
        error_of(load_piper_voice(&path)),
        error_of(dengjen_tts_piper::from_config_path(&path))
    );
}

#[cfg(feature = "piper")]
#[test]
fn the_piper_only_loader_rejects_other_backends_even_when_they_are_built_in() {
    for model_type in ["kokoro", "melotts"] {
        let (_dir, path) = config(&format!(r#"{{"model_type": "{model_type}"}}"#));
        let error = error_of(load_piper_voice(&path));
        assert!(
            error.contains(&format!("unsupported model type `{model_type}`")),
            "{error}"
        );
    }
}

#[test]
fn the_given_config_bytes_are_loaded_not_the_file_on_disk() {
    for model_type in ["piper", "kokoro", "melotts", "bark"] {
        let contents = format!(r#"{{"model_type": "{model_type}"}}"#);
        let (_dir, path) = config(&contents);
        let from_file = error_of(load_voice(&path));
        std::fs::write(&path, "replaced after the check").unwrap();
        let folder = ConfinedFolder::containing(&path);
        let from_bytes = load_voice_from_config(&folder, "config.json", contents.as_bytes());
        assert_eq!(error_of(from_bytes), from_file);
    }
}

#[test]
fn a_config_name_below_the_folder_is_rejected() {
    let contents = r#"{"model_type": "piper"}"#;
    let (dir, _path) = config(contents);
    let folder = ConfinedFolder::new(dir.path());
    let error = error_of(load_voice_from_config(
        &folder,
        "nested/config.json",
        contents.as_bytes(),
    ));
    assert!(
        error.contains("must be a single file name, got `nested/config.json`"),
        "{error}"
    );
}

#[test]
fn an_unknown_model_type_is_rejected_before_any_backend() {
    let (_dir, path) = config(r#"{"model_type": "bark"}"#);
    let error = error_of(load_voice(&path));
    assert!(error.contains("Unsupported model_type `bark`"), "{error}");
}
