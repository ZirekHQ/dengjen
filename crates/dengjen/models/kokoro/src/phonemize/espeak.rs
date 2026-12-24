//! IPA symbols to the symbols Kokoro was trained on.

/// Applied in order, each to the result of the one before.
const SUBSTITUTIONS: [(&str, &str); 17] = [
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

pub(super) fn espeak_ipa_to_kokoro(ipa: &str) -> String {
    SUBSTITUTIONS
        .iter()
        .fold(ipa.to_string(), |text, (from, to)| text.replace(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_substitution_applies() {
        for (from, to) in SUBSTITUTIONS {
            assert_eq!(
                espeak_ipa_to_kokoro(&format!("p{from}p")),
                format!("p{to}p")
            );
        }
    }

    #[test]
    fn diphthongs_keep_their_stress_mark() {
        for (ipa, kokoro) in [
            ("tˈaɪm", "tˈIm"),
            ("dʒˈɑːb", "ʤˈɑb"),
            ("tˈɔɪ", "tˈY"),
            ("hˈaʊs", "hˈWs"),
            ("bˈʌʔn\u{0329}.", "bˈʌtᵊn."),
            ("tˈɛst", "tˈɛst"),
        ] {
            assert_eq!(espeak_ipa_to_kokoro(ipa), kokoro);
        }
    }

    #[test]
    fn marks_are_removed_only_after_the_other_symbols_are_replaced() {
        assert_eq!(espeak_ipa_to_kokoro("aːɪ"), "aɪ");
        assert_eq!(espeak_ipa_to_kokoro("tʲʃ"), "tʃ");
        assert_eq!(espeak_ipa_to_kokoro("ʔʃ"), "tʃ");
    }

    #[test]
    fn overlapping_symbols_go_to_the_first_substitution() {
        assert_eq!(espeak_ipa_to_kokoro("ɔɪaɪ"), "YI");
        assert_eq!(espeak_ipa_to_kokoro("eɪʊ"), "Aʊ");
    }
}
