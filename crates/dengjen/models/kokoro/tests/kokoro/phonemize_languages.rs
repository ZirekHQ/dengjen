//! The first letter of the selected voice name decides the language.

use crate::common::{speaker, Voice};
use crate::phonemize_common::assert_phonemization_message;
use dengjen_tts_core::SynthesisConfig;

fn prefix_error(voice: &str) -> String {
    format!("Kokoro preset `{voice}` has no known language prefix")
}

fn assert_prefix_error(voice: &str) {
    let model = Voice::new("echo", &[voice]).load();
    assert_phonemization_message(
        crate::phonemize_common::result(&model, "hello"),
        &prefix_error(voice),
    );
}

#[test]
fn rule214_an_unmapped_first_letter_is_an_error() {
    assert_prefix_error("xf_a");
}

#[test]
fn rule214_a_one_letter_name_is_an_error() {
    assert_prefix_error("a");
}

#[test]
fn rule214_an_uppercase_letter_is_an_error() {
    assert_prefix_error("Af_a");
}

#[test]
fn rule214_the_selected_speaker_decides_and_none_returns_to_the_first() {
    let model = Voice::new("echo", &["xf_a", "yf_b"]).load();
    let first = prefix_error("xf_a");
    assert_phonemization_message(crate::phonemize_common::result(&model, "hi"), &first);
    model.set_fallback_synthesis_config(&speaker(1)).unwrap();
    assert_phonemization_message(
        crate::phonemize_common::result(&model, "hi"),
        &prefix_error("yf_b"),
    );
    let none = SynthesisConfig::default();
    model.set_fallback_synthesis_config(&none).unwrap();
    assert_phonemization_message(crate::phonemize_common::result(&model, "hi"), &first);
}

#[cfg(feature = "espeak")]
mod with_espeak {
    use crate::common::{speaker, Voice};
    use crate::phonemize_common::{lock_espeak, sentences};
    use dengjen_tts_core::SynthesisConfig;
    use dengjen_tts_kokoro::text_to_kokoro_phonemes;

    fn spoken(text: &str, language: &str) -> Vec<String> {
        text_to_kokoro_phonemes(text, language).unwrap()
    }

    fn assert_language(voice: &str, text: &str, language: &str, neighbour: &str) {
        let _guard = lock_espeak();
        let model = Voice::new("echo", &[voice]).load();
        let expected = spoken(text, language);
        assert_ne!(expected, spoken(text, neighbour), "`{text}` tells nothing");
        assert_eq!(sentences(&model, text), expected);
    }

    macro_rules! preset {
        ($name:ident, $voice:expr, $text:expr, $language:expr, $neighbour:expr) => {
            #[test]
            fn $name() {
                assert_language($voice, $text, $language, $neighbour);
            }
        };
    }

    preset!(
        rule214_a_is_american,
        "af_y",
        "better water",
        "en-US",
        "en-GB-x-rp"
    );
    preset!(
        rule214_b_is_british,
        "bf_y",
        "better water",
        "en-GB-x-rp",
        "en-US"
    );
    preset!(rule214_z_is_mandarin, "zf_y", "中文", "cmn", "ja");
    preset!(rule214_e_is_spanish, "ef_y", "cielo gente", "es", "it");
    preset!(rule214_f_is_french, "ff_y", "bonjour les amis", "fr", "es");
    preset!(rule214_h_is_hindi, "hf_y", "नमस्ते hello", "hi", "en-US");
    preset!(rule214_i_is_italian, "if_y", "cielo gente", "it", "es");
    preset!(rule214_p_is_brazilian, "pf_y", "bom dia", "pt-BR", "pt");
    preset!(
        rule214_two_letters_are_enough,
        "bf",
        "better water",
        "en-GB-x-rp",
        "en-US"
    );

    #[cfg(not(feature = "japanese"))]
    preset!(
        rule214_j_is_japanese_through_espeak,
        "jf_y",
        "こんにちは",
        "ja",
        "en-US"
    );

    #[test]
    fn rule214_the_selected_speaker_changes_the_language() {
        let _guard = lock_espeak();
        let model = Voice::new("echo", &["af_a", "bf_b"]).load();
        let text = "better water";
        model.set_fallback_synthesis_config(&speaker(1)).unwrap();
        assert_eq!(sentences(&model, text), spoken(text, "en-GB-x-rp"));
        let none = SynthesisConfig::default();
        model.set_fallback_synthesis_config(&none).unwrap();
        assert_eq!(sentences(&model, text), spoken(text, "en-US"));
    }
}
