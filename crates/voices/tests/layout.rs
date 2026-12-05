use dengjen_voices::{
    config_path, installed_config_path, language_matches, resolve_voices_dir, PIPER_CATALOGUE_URL,
    PIPER_FILES_BASE_URL,
};
use std::path::{Path, PathBuf};

#[test]
fn a_config_lives_under_the_model_type_and_key() {
    assert_eq!(
        config_path(Path::new("voices"), "piper", "ku"),
        Path::new("voices")
            .join("piper")
            .join("ku")
            .join("ku.onnx.json")
    );
}

#[test]
fn an_installed_config_needs_both_the_config_and_the_model() {
    let tmp = tempfile::tempdir().unwrap();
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
fn the_voices_dir_prefers_explicit_then_env_then_the_data_dir() {
    let path = |value: &str| Some(PathBuf::from(value));
    assert_eq!(
        resolve_voices_dir(path("/x"), path("/e"), path("/d")),
        path("/x")
    );
    assert_eq!(resolve_voices_dir(None, path("/e"), path("/d")), path("/e"));
    assert_eq!(
        resolve_voices_dir(None, None, path("/d")),
        Some(Path::new("/d").join("dengjen").join("voices"))
    );
    assert_eq!(resolve_voices_dir(None, None, None), None);
}

#[test]
fn a_language_query_matches_the_code_or_its_region_prefix() {
    assert!(language_matches("ku_TR", "ku"));
    assert!(language_matches("ku_TR", "KU-tr"));
    assert!(!language_matches("ku_TR", "k"));
    assert!(!language_matches("ku", "ku_TR"));
}

#[test]
fn the_piper_catalogue_defaults_point_at_piper_voices() {
    assert_eq!(
        PIPER_CATALOGUE_URL,
        "https://huggingface.co/rhasspy/piper-voices/raw/main/voices.json"
    );
    assert_eq!(
        PIPER_FILES_BASE_URL,
        "https://huggingface.co/rhasspy/piper-voices/resolve/main"
    );
}
