#![cfg(feature = "japanese")]

#[path = "piper/phonemize_common/mod.rs"]
mod phonemize_common;
use dengjen_tts_core::DengjenError;
use phonemize_common::*;
use serde_json::{json, Value};

const DICT: &str = "DENGJEN_JA_DICT_DIR";

fn voice() -> Value {
    json!({"phoneme_type": "openjtalk", "phoneme_id_map": {}})
}

// A single test, because it changes the process environment.
#[test]
fn rule172_japanese_dictionary_is_read_once_when_the_voice_loads() {
    let real = std::env::var_os(DICT).expect("set DENGJEN_JA_DICT_DIR to run japanese tests");

    std::env::remove_var(DICT);
    let without = load(voice());
    std::env::set_var(DICT, &real);
    assert_phonemization_error(&phonemize_error(&without, "はい"), DICT);

    let with = load(voice());
    std::env::set_var(DICT, "/nonexistent/ja-dict");
    assert_phonemes(&with, &[("はい", &["^ha][i$"])]);

    let dir = voice_dir("synthetic_piper_batch.onnx");
    let error = load_in(dir.path(), voice()).err().expect("load must fail");
    std::env::set_var(DICT, &real);
    assert!(
        matches!(error.kind(), DengjenError::FailedToLoadResource(m)
            if m.contains(DICT) && m.contains("/nonexistent/ja-dict")),
        "{error:?}"
    );
}
