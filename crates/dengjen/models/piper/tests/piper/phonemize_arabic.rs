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
    for text in ["مرحبا", "السلام عليكم. كيف حالك؟"] {
        let diacritized = sentences(&model, text);
        let plain = espeak_sentences(text, "ar");
        assert_eq!(diacritized.len(), plain.len(), "input {text:?}");
        assert_ne!(diacritized, plain, "input {text:?}");
    }
    // eSpeak reads the vowel of a doubled letter only when the vowel mark follows the shadda.
    let correct = espeak_sentences("الس\u{651}\u{64e}لَامُ عَلَيْكُمْ.", "ar");
    assert_eq!(sentences(&model, "السلام عليكم."), correct);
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
