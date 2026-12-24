use dengjen_tts_core::{DengjenError, DengjenModel, DengjenResult};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

pub type Model = Arc<dyn DengjenModel + Send + Sync>;

pub fn voice_dir(fixture: &str) -> TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    std::fs::copy(source, dir.path().join("model.onnx")).expect("copy fixture");
    dir
}

/// Writes a voice config, replacing top-level keys of the base config with those of `extra`.
pub fn write_config(dir: &Path, extra: Value) -> PathBuf {
    let mut config = json!({
        "audio": {"sample_rate": 22050},
        "num_speakers": 1,
        "speaker_id_map": {},
        "espeak": {"voice": "en-us"},
        "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
        "phoneme_id_map": {"^": [1], "$": [2], "_": [3], "a": [4]},
    });
    for (key, value) in extra.as_object().expect("object") {
        config[key.as_str()] = value.clone();
    }
    let path = dir.join("model.onnx.json");
    std::fs::write(&path, config.to_string()).expect("write config");
    path
}

pub fn load_in(dir: &Path, extra: Value) -> DengjenResult<Model> {
    dengjen_tts_piper::from_config_path(&write_config(dir, extra))
}

pub fn load(extra: Value) -> Model {
    let dir = voice_dir("synthetic_piper_batch.onnx");
    load_in(dir.path(), extra).expect("voice must load")
}

pub fn sentences(model: &Model, text: &str) -> Vec<String> {
    model
        .phonemize_text(text)
        .unwrap_or_else(|e| panic!("{text:?}: {e}"))
        .sentences()
        .to_vec()
}

pub fn assert_phonemes(model: &Model, cases: &[(&str, &[&str])]) {
    for (text, expected) in cases {
        assert_eq!(sentences(model, text), *expected, "input {text:?}");
    }
}

/// eSpeak's sentences for `text`, computed at call time and never recorded. Panics if eSpeak fails,
/// or if only one of `text` and the result is empty.
#[cfg(feature = "espeak")]
pub fn espeak_sentences(text: &str, voice: &str) -> Vec<String> {
    let phonemes = dengjen_phonemizer::phonemize(dengjen_phonemizer::Backend::Espeak, text, voice)
        .unwrap_or_else(|e| panic!("{text:?}: {e}"));
    assert_eq!(phonemes.sentences().is_empty(), text.is_empty(), "{text:?}");
    phonemes.sentences().to_vec()
}

#[cfg(feature = "espeak")]
pub fn assert_matches_espeak(model: &Model, voice: &str, texts: &[&str]) {
    for text in texts {
        let expected = espeak_sentences(text, voice);
        assert_eq!(sentences(model, text), expected, "input {text:?}");
    }
}

pub fn phonemize_error(model: &Model, text: &str) -> DengjenError {
    model
        .phonemize_text(text)
        .err()
        .unwrap_or_else(|| panic!("{text:?} must fail"))
}

pub fn assert_phonemization_error(error: &DengjenError, part: &str) {
    assert!(
        matches!(error.kind(), DengjenError::PhonemizationError(m) if m.contains(part)),
        "{error:?}"
    );
}
