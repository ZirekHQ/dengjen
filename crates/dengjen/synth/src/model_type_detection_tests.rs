use super::*;
use std::io::Write;

fn write_temp_config(dir: &Path, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut f = std::fs::File::create(&path).unwrap();
    f.write_all(contents.as_bytes()).unwrap();
    path
}

#[test]
fn detect_model_type_recognizes_kokoro() {
    let dir = std::env::temp_dir().join("dengjen_synth_dispatch_test_kokoro");
    std::fs::create_dir_all(&dir).unwrap();
    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "kokoro"}"#);
    assert_eq!(detect_model_type(&path).unwrap(), "kokoro");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn detect_model_type_recognizes_vits() {
    let dir = std::env::temp_dir().join("dengjen_synth_dispatch_test_vits");
    std::fs::create_dir_all(&dir).unwrap();
    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "vits"}"#);
    assert_eq!(detect_model_type(&path).unwrap(), "vits");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn detect_model_type_defaults_to_piper_when_field_absent() {
    let dir = std::env::temp_dir().join("dengjen_synth_dispatch_test_piper_default");
    std::fs::create_dir_all(&dir).unwrap();
    let path = write_temp_config(&dir, "config.json", r#"{"audio": {"sample_rate": 22050}}"#);
    assert_eq!(detect_model_type(&path).unwrap(), "piper");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn detect_model_type_errors_on_malformed_json() {
    let dir = std::env::temp_dir().join("dengjen_synth_dispatch_test_malformed");
    std::fs::create_dir_all(&dir).unwrap();
    let path = write_temp_config(&dir, "config.json", "{ not valid json");
    assert!(matches!(
        detect_model_type(&path),
        Err(DengjenError::FailedToLoadResource(_))
    ));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn detect_model_type_errors_when_file_does_not_exist() {
    let path = std::path::Path::new("/nonexistent-dengjen-synth-dispatch-test.json");
    assert!(matches!(
        detect_model_type(path),
        Err(DengjenError::FailedToLoadResource(_))
    ));
}
