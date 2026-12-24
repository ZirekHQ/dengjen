#![cfg(feature = "espeak")]

use crate::phonemize_common::*;
use serde_json::{json, Value};

fn voice(name: &str) -> Value {
    json!({"espeak": {"voice": name}})
}

#[cfg(feature = "tashkeel")]
#[test]
fn rule216_ar_voice_diacritizes_before_espeak() {
    assert_phonemes(
        &load(voice("ar")),
        &[
            ("مرحبا", &["murˈaħibˌan."]),
            ("مَرْحَبًا", &["mˈarħabˌan."]),
            (
                "السلام عليكم. كيف حالك؟",
                &["ʔasssˈalaːmˌu ʕalˈaikˌum.", "kaˌifa ħˈaːlakˌa?"],
            ),
            ("", &[]),
        ],
    );
}

#[cfg(not(feature = "tashkeel"))]
#[test]
fn rule216_ar_voice_passes_text_to_espeak_unchanged_without_tashkeel() {
    assert_phonemes(&load(voice("ar")), &[("مرحبا", &["mrħbˈaː."])]);
}

#[test]
fn rule216_only_the_ar_voice_is_diacritized() {
    assert_phonemes(&load(voice("en-us")), &[("مرحبا", &["mrħbˈaː."])]);
}
