//! OpenJTalk phoneme tokens: their one-character codes and the "n" sound variants.

const BILABIAL: &[&str] = &["m", "my", "b", "by", "p", "py"];
const ALVEOLAR: &[&str] = &["n", "ny", "t", "ty", "d", "dy", "ts", "ch"];
const VELAR: &[&str] = &["k", "ky", "kw", "g", "gy", "gw"];
const MARKS: &[&str] = &["_", "#", "[", "]", "^", "$", "?", "?!", "?.", "?~"];

/// Returns the character that stands for `token` in a voice's `phoneme_id_map`.
pub(super) fn token_to_char(token: &str) -> Option<char> {
    token_to_pua(token).or_else(|| {
        let mut chars = token.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) if !ch.is_control() => Some(ch),
            _ => None,
        }
    })
}

/// Maps a multi-character token to its Piper-Plus private-use code point (`U+E000..=U+E01C`).
fn token_to_pua(token: &str) -> Option<char> {
    match token {
        "a:" => Some('\u{E000}'),
        "i:" => Some('\u{E001}'),
        "u:" => Some('\u{E002}'),
        "e:" => Some('\u{E003}'),
        "o:" => Some('\u{E004}'),
        "cl" => Some('\u{E005}'),
        "ky" => Some('\u{E006}'),
        "kw" => Some('\u{E007}'),
        "gy" => Some('\u{E008}'),
        "gw" => Some('\u{E009}'),
        "ty" => Some('\u{E00A}'),
        "dy" => Some('\u{E00B}'),
        "py" => Some('\u{E00C}'),
        "by" => Some('\u{E00D}'),
        "ch" => Some('\u{E00E}'),
        "ts" => Some('\u{E00F}'),
        "sh" => Some('\u{E010}'),
        "zy" => Some('\u{E011}'),
        "hy" => Some('\u{E012}'),
        "ny" => Some('\u{E013}'),
        "my" => Some('\u{E014}'),
        "ry" => Some('\u{E015}'),
        "?!" => Some('\u{E016}'),
        "?." => Some('\u{E017}'),
        "?~" => Some('\u{E018}'),
        "N_m" => Some('\u{E019}'),
        "N_n" => Some('\u{E01A}'),
        "N_ng" => Some('\u{E01B}'),
        "N_uvular" => Some('\u{E01C}'),
        _ => None,
    }
}

/// Replaces each `N` with the variant that fits the next spoken phoneme, looking past marks.
pub(super) fn apply_n_phoneme_rules(tokens: &mut [&str]) {
    let mut next_phoneme = None;
    for token in tokens.iter_mut().rev() {
        let phoneme = *token;
        if MARKS.contains(&phoneme) {
            continue;
        }
        if phoneme == "N" {
            *token = n_variant_before(next_phoneme);
        }
        next_phoneme = Some(phoneme);
    }
}

fn n_variant_before(next_phoneme: Option<&str>) -> &'static str {
    match next_phoneme {
        Some(ph) if BILABIAL.contains(&ph) => "N_m",
        Some(ph) if ALVEOLAR.contains(&ph) => "N_n",
        Some(ph) if VELAR.contains(&ph) => "N_ng",
        _ => "N_uvular",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n_phoneme_rules_classify_bilabial_alveolar_velar_and_uvular_contexts() {
        let mut tokens = [
            "^", "s", "a", "N", "p", "o", "#", "a", "N", "n", "a", "i", "#", "g", "i", "N", "[",
            "k", "o", "o", "#", "h", "o", "N", "$",
        ];

        apply_n_phoneme_rules(&mut tokens);
        assert_eq!(tokens[3], "N_m");
        assert_eq!(tokens[8], "N_n");
        assert_eq!(tokens[15], "N_ng");
        assert_eq!(tokens[23], "N_uvular");
    }

    #[test]
    fn all_twenty_nine_japanese_pua_entries_match_piper_plus_contract() {
        let expected = [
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
        for (token, pua) in expected {
            assert_eq!(token_to_pua(token), Some(pua), "token {token}");
        }
        assert_eq!(token_to_pua("fw"), None);
    }
}
