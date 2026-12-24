#![cfg(feature = "espeak")]

use crate::espeak_reference::*;
use crate::phonemize_common::*;
use serde_json::{json, Value};

fn voice(name: &str) -> Value {
    json!({"espeak": {"voice": name}})
}

#[cfg(feature = "tashkeel")]
#[test]
fn rule216_ar_voice_diacritizes_before_espeak() {
    let model = load(voice("ar"));
    let engine = dengjen_tashkeel::create_inference_engine(None).unwrap();
    for text in ["مرحبا", "السلام عليكم. كيف حالك؟"] {
        let diacritized = dengjen_tashkeel::do_tashkeel(&engine, text, None, false).unwrap();
        assert_ne!(diacritized, text, "input {text:?}");
        let expected = espeak_sentences(&diacritized, "ar");
        assert_eq!(sentences(&model, text), expected, "input {text:?}");
    }
    assert_matches_espeak(&model, "ar", &["مَرْحَبًا", ""]);
}

#[cfg(not(feature = "tashkeel"))]
#[test]
fn rule216_ar_voice_passes_text_to_espeak_unchanged_without_tashkeel() {
    assert_matches_espeak(&load(voice("ar")), "ar", &["مرحبا"]);
}

#[test]
fn rule216_only_the_ar_voice_is_diacritized() {
    assert_matches_espeak(&load(voice("en-us")), "en-us", &["مرحبا"]);
}
