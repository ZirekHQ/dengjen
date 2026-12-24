//! Kana pronunciations to phonemes.

use super::kana_table::mora_phonemes;

/// Splits a kana pronunciation into the longest moras of the table. Other characters are dropped.
pub(super) fn pron_to_moras(pron: &str) -> Vec<String> {
    pron.chars()
        .filter(|kana| mora_phonemes(kana.encode_utf8(&mut [0; 4])).is_some())
        .fold(Vec::new(), |mut moras: Vec<String>, kana| {
            match moras.last_mut() {
                Some(last) if mora_phonemes(&format!("{last}{kana}")).is_some() => last.push(kana),
                _ => moras.push(kana.to_string()),
            }
            moras
        })
}

pub(super) fn moras_to_phonemes(moras: &[String]) -> String {
    moras
        .iter()
        .filter_map(|mora| mora_phonemes(mora))
        .collect()
}

/// Whether `symbol` can end the phonemes of a mora.
pub(super) fn is_tail(symbol: char) -> bool {
    matches!(symbol, 'a' | 'e' | 'i' | 'o' | 'u' | 'ʔ' | 'ɴ' | 'ː')
}

/// Rewrites the symbols of the kana table that some Kokoro vocabularies lack.
pub(super) fn fit_to_vocab(phonemes: &str) -> String {
    phonemes
        .chars()
        .fold(String::with_capacity(phonemes.len()), |mut out, symbol| {
            match replacement(symbol) {
                Some(symbols) => out.push_str(symbols),
                None => out.push(symbol),
            }
            out
        })
}

fn replacement(symbol: char) -> Option<&'static str> {
    match symbol {
        'g' => Some("ɡ"),
        'G' => Some("ɡʷ"),
        'K' => Some("kʷ"),
        'ᵝ' => Some("ʷ"),
        'ʥ' => Some("dʑ"),
        'ʦ' => Some("ts"),
        'ʨ' => Some("tɕ"),
        'ƫ' => Some("tʲ"),
        'ᶀ' => Some("bʲ"),
        'ᶁ' => Some("dʲ"),
        'ᶃ' => Some("ɡʲ"),
        'ᶄ' => Some("kʲ"),
        'ᶆ' => Some("mʲ"),
        'ᶈ' => Some("pʲ"),
        'ᶉ' => Some("rʲ"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_kana_joins_the_mora_before_it() {
        assert_eq!(pron_to_moras("キャ"), ["キャ"]);
        assert_eq!(pron_to_moras("シュッパツ"), ["シュ", "ッ", "パ", "ツ"]);
    }

    #[test]
    fn characters_outside_the_table_are_dropped() {
        assert_eq!(pron_to_moras("ア、イ’"), ["ア", "イ"]);
    }

    #[test]
    fn moras_join_into_phonemes() {
        assert_eq!(moras_to_phonemes(&pron_to_moras("コンニチワ")), "koɴniʨiwa");
    }

    #[test]
    fn a_tail_ends_a_mora() {
        assert!("aeiouʔɴː".chars().all(is_tail));
        assert!(!"k ,ɕ".chars().any(is_tail));
    }

    #[test]
    fn symbols_outside_the_vocabulary_are_rewritten() {
        assert_eq!(fit_to_vocab("gGKᵝʥʦʨ"), "ɡɡʷkʷʷdʑtstɕ");
        assert_eq!(fit_to_vocab("ƫᶀᶁᶃᶄᶆᶈᶉ"), "tʲbʲdʲɡʲkʲmʲpʲrʲ");
    }

    #[test]
    fn other_symbols_stay() {
        assert_eq!(fit_to_vocab("koɴnitɕiwa. dʑuː"), "koɴnitɕiwa. dʑuː");
    }
}
