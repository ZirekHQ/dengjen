use super::*;
use std::io::Write;

fn write_temp_config(dir: &std::path::Path, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut f = std::fs::File::create(&path).unwrap();
    f.write_all(contents.as_bytes()).unwrap();
    path
}

#[test]
fn load_voice_errors_on_a_missing_config_path() {
    let path = std::path::Path::new("/nonexistent-dengjen-grpc-load-voice-test.json");
    assert!(load_voice(path).is_err());
}

#[test]
fn load_voice_routes_kokoro_model_type_toward_the_kokoro_loader() {
    let dir = std::env::temp_dir().join("dengjen_grpc_load_voice_test_kokoro");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "kokoro"}"#);

    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete Kokoro config"),
    };
    assert!(
        err.contains("model_path"),
        "expected a Kokoro-loader error naming the missing `model_path` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_rejects_an_unknown_model_type_instead_of_loading_as_piper() {
    let dir = std::env::temp_dir().join(format!(
        "dengjen_grpc_load_voice_test_unknown_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "bark"}"#);
    let err = match load_voice(&path) {
        Err(e) => e,
        Ok(_) => panic!("expected an error for an unknown model_type"),
    };
    assert!(matches!(err, DengjenError::InvalidConfiguration(_)));
    assert!(err.to_string().contains("bark"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_routes_melotts_model_type_toward_the_melotts_loader() {
    let dir = std::env::temp_dir().join("dengjen_grpc_load_voice_test_melotts");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(
        &dir,
        "config.json",
        r#"{"model_type": "melotts", "audio": {"sample_rate": 24000}}"#,
    );
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete MeloTTS config"),
    };
    assert!(
        err.contains("phonemizer"),
        "expected a MeloTTS-loader error naming the missing `phonemizer` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}
