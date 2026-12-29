//! Canonical Piper-Plus Private Use Area (`U+E000..=U+E064`, v2) phoneme token mappings.
//!
//! Matches upstream `ayutaz/piper-plus` `piper_plus_g2p/data/pua.json` (99 entries) plus the
//! three legacy raw multi-codepoint IPA config keys (`ɔɪ`, `œ̃`, `ɐ̃`) accepted by older published
//! 6-language checkpoints.

/// Japanese OpenJTalk multi-character tokens (`U+E000..=U+E01C`, 29 entries).
pub(crate) const JAPANESE_PUA_TABLE: &[(&str, char)] = &[
    ("a:", '\u{E000}'),
    ("i:", '\u{E001}'),
    ("u:", '\u{E002}'),
    ("e:", '\u{E003}'),
    ("o:", '\u{E004}'),
    ("cl", '\u{E005}'),
    ("ky", '\u{E006}'),
    ("kw", '\u{E007}'),
    ("gy", '\u{E008}'),
    ("gw", '\u{E009}'),
    ("ty", '\u{E00A}'),
    ("dy", '\u{E00B}'),
    ("py", '\u{E00C}'),
    ("by", '\u{E00D}'),
    ("ch", '\u{E00E}'),
    ("ts", '\u{E00F}'),
    ("sh", '\u{E010}'),
    ("zy", '\u{E011}'),
    ("hy", '\u{E012}'),
    ("ny", '\u{E013}'),
    ("my", '\u{E014}'),
    ("ry", '\u{E015}'),
    ("?!", '\u{E016}'),
    ("?.", '\u{E017}'),
    ("?~", '\u{E018}'),
    ("N_m", '\u{E019}'),
    ("N_n", '\u{E01A}'),
    ("N_ng", '\u{E01B}'),
    ("N_uvular", '\u{E01C}'),
];

/// Multilingual non-Japanese multi-character tokens (`U+E01D..=U+E064`, 70 entries).
pub(crate) const MULTILINGUAL_EXTRA_PUA_TABLE: &[(&str, char)] = &[
    // Shared (`U+E01D..=U+E01E`; `U+E01F` reserved)
    ("rr", '\u{E01D}'),
    ("y_vowel", '\u{E01E}'),
    // Chinese (`U+E020..=U+E04A`, 43 entries)
    ("p\u{02B0}", '\u{E020}'),
    ("t\u{02B0}", '\u{E021}'),
    ("k\u{02B0}", '\u{E022}'),
    ("t\u{0255}", '\u{E023}'),
    ("t\u{0255}\u{02B0}", '\u{E024}'),
    ("t\u{0282}", '\u{E025}'),
    ("t\u{0282}\u{02B0}", '\u{E026}'),
    ("ts\u{02B0}", '\u{E027}'),
    ("a\u{026A}", '\u{E028}'),
    ("e\u{026A}", '\u{E029}'),
    ("a\u{028A}", '\u{E02A}'),
    ("o\u{028A}", '\u{E02B}'),
    ("an", '\u{E02C}'),
    ("\u{0259}n", '\u{E02D}'),
    ("a\u{014B}", '\u{E02E}'),
    ("\u{0259}\u{014B}", '\u{E02F}'),
    ("u\u{014B}", '\u{E030}'),
    ("ia", '\u{E031}'),
    ("i\u{025B}", '\u{E032}'),
    ("iou", '\u{E033}'),
    ("ia\u{028A}", '\u{E034}'),
    ("i\u{025B}n", '\u{E035}'),
    ("in", '\u{E036}'),
    ("ia\u{014B}", '\u{E037}'),
    ("i\u{014B}", '\u{E038}'),
    ("iu\u{014B}", '\u{E039}'),
    ("ua", '\u{E03A}'),
    ("uo", '\u{E03B}'),
    ("ua\u{026A}", '\u{E03C}'),
    ("ue\u{026A}", '\u{E03D}'),
    ("uan", '\u{E03E}'),
    ("u\u{0259}n", '\u{E03F}'),
    ("ua\u{014B}", '\u{E040}'),
    ("u\u{0259}\u{014B}", '\u{E041}'),
    ("y\u{025B}", '\u{E042}'),
    ("y\u{025B}n", '\u{E043}'),
    ("yn", '\u{E044}'),
    ("\u{027B}\u{0329}", '\u{E045}'),
    ("tone1", '\u{E046}'),
    ("tone2", '\u{E047}'),
    ("tone3", '\u{E048}'),
    ("tone4", '\u{E049}'),
    ("tone5", '\u{E04A}'),
    // Korean (`U+E04B..=U+E052`; `U+E053` reserved)
    ("p\u{0348}", '\u{E04B}'),
    ("t\u{0348}", '\u{E04C}'),
    ("k\u{0348}", '\u{E04D}'),
    ("s\u{0348}", '\u{E04E}'),
    ("t\u{0348}\u{0255}", '\u{E04F}'),
    ("k\u{031A}", '\u{E050}'),
    ("t\u{031A}", '\u{E051}'),
    ("p\u{031A}", '\u{E052}'),
    // Spanish / Portuguese / English affricates (`U+E054..=U+E055`)
    ("t\u{0283}", '\u{E054}'),
    ("d\u{0292}", '\u{E055}'),
    // French nasal vowels (`U+E056..=U+E058`)
    ("\u{025B}\u{0303}", '\u{E056}'),
    ("\u{0251}\u{0303}", '\u{E057}'),
    ("\u{0254}\u{0303}", '\u{E058}'),
    // Swedish long vowels (`U+E059..=U+E061`)
    ("i\u{02D0}", '\u{E059}'),
    ("y\u{02D0}", '\u{E05A}'),
    ("e\u{02D0}", '\u{E05B}'),
    ("\u{025B}\u{02D0}", '\u{E05C}'),
    ("\u{00F8}\u{02D0}", '\u{E05D}'),
    ("\u{0251}\u{02D0}", '\u{E05E}'),
    ("o\u{02D0}", '\u{E05F}'),
    ("u\u{02D0}", '\u{E060}'),
    ("\u{0289}\u{02D0}", '\u{E061}'),
    // PUA v2 multi-codepoint additions (`U+E062..=U+E064`)
    ("\u{0254}\u{026A}", '\u{E062}'),
    ("\u{0153}\u{0303}", '\u{E063}'),
    ("\u{0250}\u{0303}", '\u{E064}'),
];

/// Raw multi-codepoint IPA keys used in v1 multilingual `config.json` exports before PUA v2.
pub(crate) const RAW_IPA_ALIASES: &[(&str, char)] = &[
    ("\u{0254}\u{026A}", '\u{E062}'),
    ("\u{0153}\u{0303}", '\u{E063}'),
    ("\u{0250}\u{0303}", '\u{E064}'),
];

/// Maps one of the 29 multi-character Japanese OpenJTalk tokens to `U+E000..=U+E01C`.
pub(crate) fn japanese_token_to_pua(token: &str) -> Option<char> {
    JAPANESE_PUA_TABLE
        .iter()
        .find_map(|&(key, ch)| (key == token).then_some(ch))
}

/// Maps any of the 99 canonical Piper-Plus multi-character tokens to `U+E000..=U+E064`.
pub(crate) fn token_to_pua(token: &str) -> Option<char> {
    japanese_token_to_pua(token).or_else(|| {
        MULTILINGUAL_EXTRA_PUA_TABLE
            .iter()
            .find_map(|&(key, ch)| (key == token).then_some(ch))
    })
}

/// Returns the raw multi-codepoint IPA alias (`ɔɪ`, `œ̃`, `ɐ̃`) for a PUA v2 codepoint, if any.
pub(crate) fn pua_to_raw_ipa_alias(ch: char) -> Option<&'static str> {
    RAW_IPA_ALIASES
        .iter()
        .find_map(|&(raw, pua)| (pua == ch).then_some(raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn canonical_pua_tables_cover_all_99_entries_without_collisions() {
        assert_eq!(
            JAPANESE_PUA_TABLE.len() + MULTILINGUAL_EXTRA_PUA_TABLE.len(),
            99
        );
        let mut seen_tokens = HashSet::new();
        let mut seen_chars = HashSet::new();
        for &(token, ch) in JAPANESE_PUA_TABLE
            .iter()
            .chain(MULTILINGUAL_EXTRA_PUA_TABLE.iter())
        {
            assert!(seen_tokens.insert(token), "duplicate token `{token}`");
            assert!(
                seen_chars.insert(ch),
                "duplicate codepoint U+{:04X}",
                u32::from(ch)
            );
            assert!(('\u{E000}'..='\u{E064}').contains(&ch));
            assert_eq!(token_to_pua(token), Some(ch));
        }
        for reserved in ['\u{E01F}', '\u{E053}'] {
            assert!(!seen_chars.contains(&reserved));
        }
    }

    #[test]
    fn raw_ipa_aliases_round_trip_with_pua_v2_codepoints() {
        assert_eq!(token_to_pua("ɔɪ"), Some('\u{E062}'));
        assert_eq!(token_to_pua("œ\u{0303}"), Some('\u{E063}'));
        assert_eq!(token_to_pua("ɐ\u{0303}"), Some('\u{E064}'));
        assert_eq!(pua_to_raw_ipa_alias('\u{E062}'), Some("ɔɪ"));
        assert_eq!(pua_to_raw_ipa_alias('\u{E063}'), Some("œ\u{0303}"));
        assert_eq!(pua_to_raw_ipa_alias('\u{E064}'), Some("ɐ\u{0303}"));
        assert_eq!(pua_to_raw_ipa_alias('\u{E000}'), None);
    }
}
