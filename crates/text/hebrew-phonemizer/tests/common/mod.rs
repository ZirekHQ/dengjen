#![allow(dead_code)]

use dengjen_hebrew_phonemizer::{create_nakdimon_engine, text_to_hebrew_phonemes, NakdimonEngine};
use dengjen_tts_core::DengjenError;
use std::path::PathBuf;

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.onnx"))
}

pub fn engine(name: &str) -> NakdimonEngine {
    let path = fixture(name);
    assert!(path.is_file(), "missing fixture {}", path.display());
    create_nakdimon_engine(&path).expect("fixture must load")
}

pub fn sentences(engine: &NakdimonEngine, text: &str) -> Vec<String> {
    text_to_hebrew_phonemes(engine, text)
        .expect("phonemization must succeed")
        .sentences()
        .to_vec()
}

pub fn message(error: DengjenError) -> String {
    match error {
        DengjenError::InferenceError(message) => message,
        other => panic!("expected InferenceError, got {other:?}"),
    }
}

/// Asserts the phonemes of fully pointed text. The `rank_2` model rejects every run, so a case
/// that runs the model fails the test.
pub fn assert_pointed(cases: &[(&str, &str)]) {
    let engine = engine("rank_2");
    for (text, ipa) in cases {
        assert_eq!(sentences(&engine, text), [*ipa], "input {text:?}");
    }
}
