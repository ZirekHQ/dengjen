//! RULE-156: backend selection from the voice config. Missing `model_type` means Piper.
//! Non-string `model_type` values are covered in `approved_changes.rs`.
mod common;

use common::*;
use dengjen_tts::{detect_model_type, load_voice_with, read_model_type, ModelType};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn config(dir: &tempfile::TempDir, body: &str) -> PathBuf {
    let path = dir.path().join("config.json");
    std::fs::write(&path, body).expect("write config");
    path
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

#[test]
fn rule156_every_supported_spelling_parses() {
    assert_eq!(ModelType::from_str("piper").unwrap(), ModelType::Piper);
    assert_eq!(ModelType::from_str("vits").unwrap(), ModelType::Piper);
    assert_eq!(ModelType::from_str("kokoro").unwrap(), ModelType::Kokoro);
    assert_eq!(ModelType::from_str("melotts").unwrap(), ModelType::MeloTts);
}

#[test]
fn rule156_spelling_is_exact_and_case_sensitive() {
    for value in [
        "", "Piper", "PIPER", "Kokoro", "melo", "MeloTTS", "piperr", " piper", "piper ",
    ] {
        let expected = format!(
            "Unsupported model_type `{value}`: expected one of `piper`, `vits`, `kokoro`, `melotts`"
        );
        match ModelType::from_str(value) {
            Err(DengjenError::InvalidConfiguration(message)) => assert_eq!(message, expected),
            other => panic!("`{value}` must be rejected, got {other:?}"),
        }
    }
}

#[test]
fn rule156_display_and_as_str_use_the_canonical_spelling() {
    assert_eq!(ModelType::Piper.to_string(), "piper");
    assert_eq!(ModelType::Kokoro.to_string(), "kokoro");
    assert_eq!(ModelType::MeloTts.to_string(), "melotts");
    assert_eq!(ModelType::from_str("vits").unwrap().to_string(), "piper");
    assert_eq!(ModelType::MeloTts.as_str(), "melotts");
}

#[test]
fn model_type_is_copy_eq_hash_debug_send_sync() {
    fn bounds<T: Copy + Eq + std::hash::Hash + std::fmt::Debug + Send + Sync>() {}
    bounds::<ModelType>();
    assert_eq!(format!("{:?}", ModelType::MeloTts), "MeloTts");
}

#[test]
fn rule156_detect_returns_the_raw_string_without_validating_it() {
    let dir = temp();
    for (body, expected) in [
        (r#"{"model_type": "kokoro"}"#, "kokoro"),
        (r#"{"model_type": "vits"}"#, "vits"),
        (r#"{"model_type": "bark"}"#, "bark"),
        (r#"{"model_type": "Kokoro"}"#, "Kokoro"),
        (r#"{"model_type": ""}"#, ""),
    ] {
        assert_eq!(
            detect_model_type(&config(&dir, body)).unwrap(),
            expected,
            "{body}"
        );
    }
}

#[test]
fn rule156_a_missing_model_type_field_means_piper() {
    let dir = temp();
    assert_eq!(detect_model_type(&config(&dir, "{}")).unwrap(), "piper");
    let with_other = config(&dir, r#"{"audio": {"sample_rate": 22050}}"#);
    assert_eq!(detect_model_type(&with_other).unwrap(), "piper");
    assert_eq!(read_model_type(&with_other).unwrap(), ModelType::Piper);
}

#[test]
fn rule156_detect_reports_a_malformed_config_with_the_path_and_parser_message() {
    let dir = temp();
    let path = config(&dir, "{not json");
    let error = detect_model_type(&path).unwrap_err();
    assert!(matches!(error, DengjenError::FailedToLoadResource(_)));
    let expected = format!(
        "Failed to parse model config from file: `{}`. Caused by: `key must be a string at line 1 column 2`",
        path.display()
    );
    assert_eq!(error.message(), expected);
    assert_eq!(
        error.to_string(),
        format!("Failed to load resource: {expected}")
    );
}

#[test]
fn rule156_detect_reports_a_missing_file_with_the_path() {
    let dir = temp();
    let path = dir.path().join("absent.json");
    let error = detect_model_type(&path).unwrap_err();
    assert!(matches!(error, DengjenError::FailedToLoadResource(_)));
    let prefix = format!(
        "Failed to read model config: `{}`. Caused by: `",
        path.display()
    );
    assert!(error.message().starts_with(&prefix), "{}", error.message());
    assert!(error.message().ends_with('`'));
}

#[test]
fn rule156_read_model_type_maps_every_spelling() {
    let dir = temp();
    for (spelling, expected) in [
        ("piper", ModelType::Piper),
        ("vits", ModelType::Piper),
        ("kokoro", ModelType::Kokoro),
        ("melotts", ModelType::MeloTts),
    ] {
        let path = config(&dir, &format!(r#"{{"model_type": "{spelling}"}}"#));
        assert_eq!(read_model_type(&path).unwrap(), expected, "{spelling}");
    }
}

#[test]
fn rule156_read_model_type_rejects_an_unknown_string_with_the_exact_text() {
    let dir = temp();
    let error = read_model_type(&config(&dir, r#"{"model_type": "bark"}"#)).unwrap_err();
    assert!(matches!(
        error,
        DengjenError::InvalidConfiguration(ref m)
            if m == "Unsupported model_type `bark`: expected one of `piper`, `vits`, `kokoro`, `melotts`"
    ));
}

#[test]
fn rule156_read_model_type_forwards_read_and_parse_failures() {
    let dir = temp();
    let malformed = read_model_type(&config(&dir, "[")).unwrap_err();
    assert!(matches!(malformed, DengjenError::FailedToLoadResource(_)));
    let missing = read_model_type(&dir.path().join("nope.json")).unwrap_err();
    assert!(matches!(missing, DengjenError::FailedToLoadResource(_)));
}

#[test]
fn rule156_load_voice_with_hands_the_detected_type_and_path_to_the_loader() {
    let dir = temp();
    let path = config(&dir, r#"{"model_type": "kokoro"}"#);
    let result = load_voice_with(&path, |model_type, seen| {
        Err(DengjenError::OperationError(format!(
            "saw {model_type} at {}",
            seen.display()
        )))
    });
    let expected = format!("saw kokoro at {}", path.display());
    assert!(matches!(result, Err(DengjenError::OperationError(m)) if m == expected));
}

#[test]
fn rule156_load_voice_with_returns_the_loaders_model_unchanged() {
    let dir = temp();
    let path = config(&dir, r#"{"model_type": "vits"}"#);
    let (model, _) = Fake::new(vec![]).model();
    let given = Arc::clone(&model);
    let loaded = load_voice_with(&path, move |model_type, _| {
        assert_eq!(model_type, ModelType::Piper);
        Ok(given)
    });
    let loaded = loaded.unwrap_or_else(|e| panic!("loader result lost: {e}"));
    assert!(std::ptr::addr_eq(Arc::as_ptr(&loaded), Arc::as_ptr(&model)));
}

#[test]
fn rule156_load_voice_with_never_calls_the_loader_when_detection_fails() {
    let dir = temp();
    let bodies = [r#"{"model_type": "bark"}"#, "{oops", ""];
    for body in bodies {
        let called = AtomicBool::new(false);
        let path = config(&dir, body);
        let result = load_voice_with(&path, |_, _| {
            called.store(true, Ordering::SeqCst);
            Err(DengjenError::OperationError("loader ran".to_string()))
        });
        assert!(result.is_err(), "{body}");
        assert!(!called.load(Ordering::SeqCst), "loader ran for {body:?}");
    }
    let absent = dir.path().join("absent.json");
    assert!(load_voice_with(&absent, |_, _| unreachable!("loader must not run")).is_err());
}

#[test]
fn rule156_load_voice_with_reports_the_detection_error_unchanged() {
    let dir = temp();
    let path = config(&dir, r#"{"model_type": "bark"}"#);
    let direct = read_model_type(&path).unwrap_err().to_string();
    let via_loader = load_voice_with(&path, |_, _| unreachable!("loader must not run"));
    assert_eq!(expect_err(via_loader).to_string(), direct);
}
