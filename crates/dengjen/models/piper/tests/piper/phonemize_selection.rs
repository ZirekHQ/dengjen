use crate::phonemize_common::*;
use serde_json::json;

#[test]
fn rule216_text_voices_return_one_nfd_sentence_even_for_a_ku_voice() {
    for voice in ["en-us", "ku"] {
        let model = load(json!({"phoneme_type": "text", "espeak": {"voice": voice}}));
        assert_phonemes(
            &model,
            &[
                ("é Hello.", &["e\u{301} Hello."]),
                ("e\u{301}", &["e\u{301}"]),
                ("a. b? c", &["a. b? c"]),
                ("", &[""]),
            ],
        );
    }
}

#[cfg(feature = "espeak")]
#[test]
fn rule216_absent_and_espeak_phoneme_type_use_espeak_for_other_voices() {
    for extra in [json!({}), json!({"phoneme_type": "espeak"})] {
        assert_phonemes(
            &load(extra),
            &[
                ("Silav! Tu çawa yî?", &["sˈɪlæv!", "tˈuː sˈɑːwə ji?"]),
                ("", &[]),
            ],
        );
    }
}

#[cfg(not(feature = "espeak"))]
#[test]
fn rule216_espeak_voices_load_but_fail_without_the_espeak_feature() {
    let model = load(json!({}));
    let error = phonemize_error(&model, "hello");
    assert_phonemization_error(&error, "requires espeak-based phonemization");
}

#[cfg(feature = "kurmanji")]
#[test]
fn rule216_ku_voices_and_kurmanji_type_use_the_kurmanji_phonemizer() {
    for extra in [
        json!({"espeak": {"voice": "ku"}}),
        json!({"espeak": {"voice": "ku"}, "phoneme_type": "espeak"}),
        json!({"phoneme_type": "kurmanji"}),
    ] {
        assert_phonemes(
            &load(extra),
            &[
                ("Silav! Tu çawa yî?", &["sɪlˈav!", "tʊ tʃˈawa jˈi?"]),
                (
                    "Ez diçim 25 pirtûkan.",
                    &["ɛz dɪtʃˈɪm bˈɪstupˈendʒ pˌɪrtukˈan."],
                ),
                ("مرحبا", &[]),
            ],
        );
    }
}

#[cfg(feature = "espeak")]
fn assert_ku_on_espeak(use_espeak: bool) {
    let model = load(json!({"espeak": {"voice": "ku"}, "kurmanji_use_espeak": use_espeak}));
    assert_phonemes(
        &model,
        &[
            ("Silav! Tu çawa yî?", &["sɪlˈav!", "tˈʊ tʃˈawa jˈi?"]),
            (
                "Ez diçim 25 pirtûkan.",
                &["ɛz dɪtʃˈɪm bˈɪstupˈendʒ pɪrtˈukan."],
            ),
        ],
    );
}

#[cfg(feature = "espeak")]
#[test]
fn rule216_kurmanji_use_espeak_keeps_a_ku_voice_on_espeak() {
    assert_ku_on_espeak(true);
}

#[cfg(all(feature = "espeak", not(feature = "kurmanji")))]
#[test]
fn rule216_ku_voices_stay_on_espeak_without_the_kurmanji_feature() {
    assert_ku_on_espeak(false);
}

#[cfg(not(feature = "espeak"))]
#[test]
fn rule216_ku_voice_needing_espeak_fails_without_the_espeak_feature() {
    let model = load(json!({"espeak": {"voice": "ku"}, "kurmanji_use_espeak": true}));
    let error = phonemize_error(&model, "Silav");
    assert_phonemization_error(&error, "requires espeak-based phonemization");
}

#[cfg(not(feature = "kurmanji"))]
#[test]
fn rule216_kurmanji_type_fails_on_use_without_the_kurmanji_feature() {
    let model = load(json!({"phoneme_type": "kurmanji"}));
    let error = phonemize_error(&model, "Silav");
    assert_phonemization_error(&error, "requires the `kurmanji` feature");
}
