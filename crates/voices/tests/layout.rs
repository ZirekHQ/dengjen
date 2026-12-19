//! Voices folder, installed-voice paths and language matching (RULE-084, RULE-083).
mod common;

use dengjen_voices::{
    config_path, installed_config_path, language_matches, model_path, resolve_voices_dir,
    PIPER_MODEL_TYPE, VOICES_DIR_ENV,
};
use std::path::{Path, PathBuf};

#[test]
fn rule084_a_config_lives_under_the_model_type_and_key() {
    assert_eq!(
        config_path(Path::new("voices"), "piper", "ku"),
        Path::new("voices")
            .join("piper")
            .join("ku")
            .join("ku.onnx.json")
    );
}

#[test]
fn rule084_a_model_lives_beside_its_config() {
    assert_eq!(
        model_path(Path::new("voices"), "stt", "ku_TR-x-medium"),
        Path::new("voices")
            .join("stt")
            .join("ku_TR-x-medium")
            .join("ku_TR-x-medium.onnx")
    );
}

#[test]
fn rule084_an_installed_config_needs_both_the_config_and_the_model() {
    let tmp = common::tmp();
    let dir = tmp.path().join("piper").join("ku");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ku.onnx.json"), "{}").unwrap();
    assert_eq!(installed_config_path(tmp.path(), "piper", "ku"), None);
    std::fs::write(dir.join("ku.onnx"), "").unwrap();
    assert_eq!(
        installed_config_path(tmp.path(), "piper", "ku"),
        Some(dir.join("ku.onnx.json"))
    );
}

#[test]
fn rule084_a_directory_named_like_the_model_is_not_an_installed_model() {
    let tmp = common::tmp();
    let dir = tmp.path().join("piper").join("ku");
    std::fs::create_dir_all(dir.join("ku.onnx")).unwrap();
    std::fs::write(dir.join("ku.onnx.json"), "{}").unwrap();
    assert_eq!(installed_config_path(tmp.path(), "piper", "ku"), None);
}

#[test]
fn rule084_the_voices_dir_prefers_explicit_then_env_then_the_data_dir() {
    let path = |value: &str| Some(PathBuf::from(value));
    assert_eq!(
        resolve_voices_dir(path("/x"), path("/e"), path("/d")),
        path("/x")
    );
    assert_eq!(resolve_voices_dir(path("/x"), None, None), path("/x"));
    assert_eq!(resolve_voices_dir(None, path("/e"), path("/d")), path("/e"));
    assert_eq!(
        resolve_voices_dir(None, None, path("/d")),
        Some(Path::new("/d").join("dengjen").join("voices"))
    );
    assert_eq!(resolve_voices_dir(None, None, None), None);
}

#[test]
fn rule084_the_documented_names_and_defaults() {
    assert_eq!(VOICES_DIR_ENV, "DENGJEN_VOICES_DIR");
    assert_eq!(PIPER_MODEL_TYPE, "piper");
}

#[test]
fn rule083_a_language_query_matches_the_code_or_its_language_prefix() {
    assert!(language_matches("ku_TR", "ku"));
    assert!(language_matches("ku_TR", "KU-tr"));
    assert!(language_matches("KU_tr", "ku_TR"));
    assert!(language_matches("ku", "ku"));
    assert!(!language_matches("ku_TR", "k"));
    assert!(!language_matches("ku", "ku_TR"));
    assert!(!language_matches("kuTR", "ku"));
}

#[test]
fn rule083_an_empty_query_matches_only_an_empty_code() {
    assert!(!language_matches("ku_TR", ""));
    assert!(language_matches("", ""));
}
