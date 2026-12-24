//! eSpeak IPA rewritten into Kokoro symbols.
//! eSpeak output is read at run time and never stored here.

#[cfg(not(feature = "espeak"))]
mod without_espeak {
    use crate::common::Voice;
    use crate::phonemize_common::assert_phonemization_message;
    use dengjen_tts_kokoro::text_to_kokoro_phonemes;

    const DISABLED: &str = "Kokoro phonemization requires the `espeak` feature \
        (GPL-3.0-or-later, via espeak-ng), but it is disabled";

    #[test]
    fn rule021_the_public_function_reports_the_disabled_feature() {
        assert_phonemization_message(text_to_kokoro_phonemes("hello", "en-US"), DISABLED);
        assert_phonemization_message(text_to_kokoro_phonemes("", "zz"), DISABLED);
    }

    #[test]
    fn rule021_the_model_reports_the_disabled_feature() {
        let model = Voice::new("echo", &["af_a"]).load();
        assert_phonemization_message(crate::phonemize_common::result(&model, "hello"), DISABLED);
    }
}

#[cfg(feature = "espeak")]
mod with_espeak {
    use crate::common::Voice;
    use crate::phonemize_common::{assert_phonemization_message, lock_espeak, sentences};
    use dengjen_phonemizer::{phonemize, Backend};
    use dengjen_tts_kokoro::text_to_kokoro_phonemes;

    const TABLE: [(&str, &str); 17] = [
        ("aɪ", "I"),
        ("aʊ", "W"),
        ("dʒ", "ʤ"),
        ("eɪ", "A"),
        ("tʃ", "ʧ"),
        ("ɔɪ", "Y"),
        ("oʊ", "O"),
        ("ɚ", "əɹ"),
        ("r", "ɹ"),
        ("x", "k"),
        ("ç", "k"),
        ("ɐ", "ə"),
        ("ɬ", "l"),
        ("ʔ", "t"),
        ("n\u{0329}", "ᵊn"),
        ("ʲ", ""),
        ("ː", ""),
    ];

    fn raw(text: &str, language: &str) -> Vec<String> {
        phonemize(Backend::Espeak, text, language)
            .expect("eSpeak NG and its data are required")
            .sentences()
            .to_vec()
    }

    fn rewritten(sentence: &str) -> String {
        TABLE
            .iter()
            .fold(sentence.to_string(), |s, (from, to)| s.replace(from, to))
    }

    fn assert_rewrites(symbol: &str, language: &str, text: &str) {
        let _guard = lock_espeak();
        let raw = raw(text, language);
        assert!(
            raw.iter().any(|s| s.contains(symbol)),
            "`{text}` no longer yields `{symbol}`, so it tests nothing"
        );
        let actual = text_to_kokoro_phonemes(text, language).unwrap();
        let expected: Vec<String> = raw.iter().map(|s| rewritten(s)).collect();
        assert_eq!(actual, expected);
        assert!(actual.iter().all(|s| !s.contains(symbol)));
    }

    macro_rules! substitution {
        ($name:ident, $symbol:expr, $language:expr, $text:expr) => {
            #[test]
            fn $name() {
                assert_rewrites($symbol, $language, $text);
            }
        };
    }

    substitution!(rule021_ai_diphthong_is_composed, "aɪ", "en-US", "my");
    substitution!(rule021_au_diphthong_is_composed, "aʊ", "en-US", "cow");
    substitution!(rule021_dz_affricate_is_composed, "dʒ", "en-US", "judge");
    substitution!(rule021_ei_diphthong_is_composed, "eɪ", "en-US", "say");
    substitution!(rule021_tsh_affricate_is_composed, "tʃ", "en-US", "church");
    substitution!(rule021_oi_diphthong_is_composed, "ɔɪ", "en-US", "boy");
    substitution!(rule021_ou_diphthong_is_composed, "oʊ", "en-US", "go");
    substitution!(rule021_rhotic_schwa_is_split, "ɚ", "en-US", "butter");
    substitution!(rule021_r_is_turned, "r", "es", "perro");
    substitution!(rule021_x_becomes_k, "x", "es", "jamón");
    substitution!(rule021_c_cedilla_becomes_k, "ç", "de", "ich");
    substitution!(rule021_turned_a_becomes_schwa, "ɐ", "en-US", "about");
    substitution!(rule021_lateral_fricative_becomes_l, "ɬ", "cy", "Llanelli");
    substitution!(rule021_glottal_stop_becomes_t, "ʔ", "en-US", "button");
    substitution!(rule021_syllabic_n, "n\u{0329}", "en-US", "button");
    substitution!(rule021_palatal_mark_is_deleted, "ʲ", "ru", "пять");
    substitution!(rule021_length_mark_is_deleted, "ː", "de", "habe");

    #[test]
    fn rule021_the_model_applies_the_same_table() {
        let _guard = lock_espeak();
        let model = Voice::new("echo", &["af_a"]).load();
        let text = "My cow. The judge said church. About a button.";
        let expected: Vec<String> = raw(text, "en-US").iter().map(|s| rewritten(s)).collect();
        assert_ne!(expected, raw(text, "en-US"));
        assert_eq!(sentences(&model, text), expected);
    }

    #[test]
    fn rule021_each_sentence_is_one_entry() {
        let _guard = lock_espeak();
        let text = "Hello there. General Kenobi! Why?";
        let actual = text_to_kokoro_phonemes(text, "en-US").unwrap();
        assert_eq!(actual.len(), 3, "{actual:?}");
        assert!(actual.iter().all(|s| !s.trim().is_empty()));
    }

    #[test]
    fn rule021_empty_text_has_no_sentences() {
        let _guard = lock_espeak();
        let actual = text_to_kokoro_phonemes("", "en-US").unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn rule021_blank_text_with_a_newline_yields_the_espeak_entries() {
        let _guard = lock_espeak();
        let actual = text_to_kokoro_phonemes("  \n ", "en-US").unwrap();
        assert_eq!(actual.len(), 2, "{actual:?}");
        assert_eq!(actual, raw("  \n ", "en-US"));
    }

    #[test]
    fn rule021_language_switch_flags_are_stripped() {
        let _guard = lock_espeak();
        let actual = text_to_kokoro_phonemes("Hello معناها مرحباً", "ar").unwrap();
        assert!(!actual.concat().is_empty());
        assert!(!actual.concat().contains('('), "{actual:?}");
    }

    #[test]
    fn rule021_kurmanji_stays_on_espeak_whatever_the_routing_table_says() {
        let _guard = lock_espeak();
        let text = "Xwendekar 3,5 pirtûk xwendin.";
        let expected: Vec<String> = raw(text, "ku").iter().map(|s| rewritten(s)).collect();
        assert_eq!(text_to_kokoro_phonemes(text, "ku").unwrap(), expected);
    }

    #[test]
    fn rule021_an_unknown_language_is_a_phonemization_error() {
        let _guard = lock_espeak();
        assert_phonemization_message(
            text_to_kokoro_phonemes("x", "zz"),
            "Failed to phonemize given text using espeak-ng. Error: \
             eSpeak-ng Error :eSpeak-ng has no voice named `zz`",
        );
    }
}
