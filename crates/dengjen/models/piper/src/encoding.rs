//! Encoding of phonemes to a voice's token IDs.

use crate::config::PhonemeType;
use dengjen_tts_core::{DengjenError, DengjenResult};
use std::collections::HashMap;

pub(crate) type PhonemeIdMap = HashMap<String, Vec<i64>>;

const PAD: &str = "_";
const BOS: &str = "^";
const EOS: &str = "$";

/// The IDs of the tokens every voice needs around and between its phonemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TokenIds {
    pub(crate) pad: i64,
    pub(crate) bos: i64,
    pub(crate) eos: i64,
}

impl TokenIds {
    /// # Errors
    ///
    /// [`DengjenError::InvalidConfiguration`] if `map` has no ID for one of the tokens.
    pub(crate) fn from_map(map: &PhonemeIdMap) -> DengjenResult<Self> {
        Ok(Self {
            pad: required_id(map, PAD)?,
            bos: required_id(map, BOS)?,
            eos: required_id(map, EOS)?,
        })
    }
}

fn required_id(map: &PhonemeIdMap, token: &str) -> DengjenResult<i64> {
    first_id(map, token).ok_or_else(|| {
        DengjenError::InvalidConfiguration(format!(
            "Voice config's `phoneme_id_map` has no id for the required token `{token}`"
        ))
    })
}

fn first_id(map: &PhonemeIdMap, symbol: &str) -> Option<i64> {
    map.get(symbol)?.first().copied()
}

/// Encodes one sentence in the token layout its `phoneme_type` was trained with.
pub(crate) fn encode(
    phoneme_type: PhonemeType,
    map: &PhonemeIdMap,
    phonemes: &str,
    tokens: TokenIds,
) -> Vec<i64> {
    let TokenIds { pad, bos, eos } = tokens;
    match phoneme_type {
        PhonemeType::Openjtalk => encode_openjtalk(map, phonemes, bos, eos),
        PhonemeType::Multilingual => encode_multilingual(map, phonemes, tokens),
        // Upstream Piper's pinyin layout has no PAD after BOS and pads whole syllables.
        PhonemeType::Pinyin => encode_padded(&[bos], map, phonemes, tokens, ends_pinyin_group),
        PhonemeType::Espeak | PhonemeType::Text | PhonemeType::Hebrew | PhonemeType::Kurmanji => {
            encode_padded(&[bos, pad], map, phonemes, tokens, |_| true)
        }
    }
}

/// Encodes a sentence as BOS, PAD, each matched phoneme id followed by PAD, then EOS.
///
/// The longest key of `phoneme_id_map` wins at each position, and characters it does not hold are
/// dropped.
pub fn map_phonemes_to_ids(
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    phonemes: &str,
    pad_id: i64,
    bos_id: i64,
    eos_id: i64,
) -> Vec<i64> {
    let tokens = TokenIds {
        pad: pad_id,
        bos: bos_id,
        eos: eos_id,
    };
    encode_padded(&[bos_id, pad_id], phoneme_id_map, phonemes, tokens, |_| {
        true
    })
}

/// Encodes `phonemes` after `prefix`, then EOS. PAD follows a matched ID when `pads_after` accepts
/// its symbol.
fn encode_padded(
    prefix: &[i64],
    map: &PhonemeIdMap,
    phonemes: &str,
    tokens: TokenIds,
    pads_after: fn(&str) -> bool,
) -> Vec<i64> {
    let matcher = SymbolMatcher::new(map);
    let mut ids = prefix.to_vec();
    let mut rest = phonemes;
    while let Some(first) = rest.chars().next() {
        let width = match matcher.longest_match(rest) {
            Some((symbol, id)) => {
                ids.push(id);
                ids.extend(pads_after(symbol).then_some(tokens.pad));
                symbol.len()
            }
            None => first.len_utf8(),
        };
        rest = rest.get(width..).unwrap_or_default();
    }
    ids.push(tokens.eos);
    ids
}

/// Finds the longest symbol of a phoneme map at the start of a text.
struct SymbolMatcher<'a> {
    map: &'a PhonemeIdMap,
    longest_by_first_char: HashMap<char, usize>,
}

impl<'a> SymbolMatcher<'a> {
    fn new(map: &'a PhonemeIdMap) -> Self {
        let mut longest_by_first_char = HashMap::new();
        for symbol in map.keys() {
            let Some(first) = symbol.chars().next() else {
                continue;
            };
            let longest = longest_by_first_char.entry(first).or_insert(0);
            *longest = symbol.chars().count().max(*longest);
        }
        Self {
            map,
            longest_by_first_char,
        }
    }

    fn longest_match<'t>(&self, text: &'t str) -> Option<(&'t str, i64)> {
        let longest = *self.longest_by_first_char.get(&text.chars().next()?)?;
        let ends: Vec<usize> = text
            .char_indices()
            .take(longest)
            .map(|(start, ch)| start + ch.len_utf8())
            .collect();
        ends.into_iter().rev().find_map(|end| {
            let symbol = text.get(..end)?;
            Some((symbol, first_id(self.map, symbol)?))
        })
    }
}

/// Whether upstream Piper pads after a pinyin symbol: tones and pauses only, never initials or
/// finals.
fn ends_pinyin_group(symbol: &str) -> bool {
    matches!(
        symbol,
        "1" | "2"
            | "3"
            | "4"
            | "5"
            | "。"
            | "."
            | "？"
            | "?"
            | "！"
            | "!"
            | "—"
            | "…"
            | "、"
            | "，"
            | ","
            | "："
            | ":"
            | "；"
            | ";"
            | " "
    )
}

/// Encodes an OpenJTalk token sequence without inter-phoneme `PAD` insertion.
///
/// OpenJTalk emits `^`, inline Kurihara accent markers (`[`, `]`, `#`), `pau` pauses (`_`), and
/// sentence-final markers (`$`, `?`, `?!`, `?.`, `?~`) directly in the phoneme sequence.
pub(crate) fn encode_openjtalk(
    map: &PhonemeIdMap,
    phonemes: &str,
    bos_id: i64,
    eos_id: i64,
) -> Vec<i64> {
    let lookup = |ch: char| resolve_openjtalk_symbol(map, ch).map(|(_, id)| id);
    let phonemes = crate::phonemize::strip_inline_prosody(phonemes);
    let (first, body) = match phonemes.strip_prefix('^') {
        Some(body) => (lookup('^').unwrap_or(bos_id), body),
        None => (bos_id, phonemes),
    };
    let (last, body) = match split_sentence_end(body) {
        Some((body, marker)) => (lookup(marker).unwrap_or(eos_id), body),
        None => (eos_id, body),
    };
    let known = body.chars().filter_map(|ch| {
        let id = lookup(ch);
        if id.is_none() {
            tracing::warn!(
                target: "dengjen_tts_piper::config",
                phoneme = %ch.escape_unicode(),
                "dropping a phoneme the voice cannot encode"
            );
        }
        id
    });
    std::iter::once(first).chain(known).chain([last]).collect()
}

/// Splits a sentence-final marker off `body`.
fn split_sentence_end(body: &str) -> Option<(&str, char)> {
    let marker = body
        .chars()
        .next_back()
        .filter(|ch| matches!(ch, '$' | '?' | '\u{E016}' | '\u{E017}' | '\u{E018}'))?;
    Some((body.strip_suffix(marker)?, marker))
}

/// Resolves a PUA-mapped OpenJTalk character against `map`, applying the 53-symbol
/// `css10_ja` fallbacks for `N` variants, extended question markers, and devoiced
/// vowels when the exact symbol is absent.
///
/// Phonemization and encoding share it so kept tokens and prosody rows stay aligned.
pub(crate) fn resolve_openjtalk_symbol(map: &PhonemeIdMap, ch: char) -> Option<(char, i64)> {
    let exact =
        |target: char| first_id(map, target.encode_utf8(&mut [0_u8; 4])).map(|id| (target, id));
    exact(ch).or_else(|| match ch {
        '\u{E019}'..='\u{E01C}' => exact('N'),
        '\u{E016}'..='\u{E018}' => exact('?').or_else(|| exact('$')),
        '?' => exact('$'),
        'A' | 'I' | 'U' | 'E' | 'O' => exact(ch.to_ascii_lowercase()),
        _ => None,
    })
}

fn lookup_char_id(map: &PhonemeIdMap, ch: char) -> Option<i64> {
    first_id(map, ch.encode_utf8(&mut [0_u8; 4]))
}

fn resolve_multilingual_char_id(map: &PhonemeIdMap, ch: char) -> Option<i64> {
    if let Some((_, id)) = resolve_openjtalk_symbol(map, ch) {
        return Some(id);
    }
    if let Some(raw) = crate::phonemize::pua_to_raw_ipa_alias(ch) {
        if let Some(id) = first_id(map, raw) {
            return Some(id);
        }
    }
    match ch {
        '\u{E063}' => lookup_char_id(map, '\u{E056}'),
        '\u{E064}' => lookup_char_id(map, 'ã'),
        'ɡ' => lookup_char_id(map, 'g'),
        'g' => lookup_char_id(map, 'ɡ'),
        'ɐ' => lookup_char_id(map, 'ə').or_else(|| lookup_char_id(map, 'a')),
        'ᵻ' => lookup_char_id(map, 'ɪ').or_else(|| lookup_char_id(map, 'i')),
        'ɝ' => lookup_char_id(map, 'ɚ').or_else(|| lookup_char_id(map, 'ɜ')),
        'ɫ' => lookup_char_id(map, 'l'),
        'ʝ' => lookup_char_id(map, 'ʎ').or_else(|| lookup_char_id(map, 'j')),
        _ => None,
    }
}

fn match_multilingual_token(
    map: &PhonemeIdMap,
    chars: &[char],
    cursor: usize,
    stop_at_pad: bool,
) -> Option<(usize, i64)> {
    let &ch = chars.get(cursor)?;
    if stop_at_pad && ch == '_' {
        return resolve_multilingual_char_id(map, '_').map(|id| (1, id));
    }
    let max_span = if stop_at_pad {
        chars
            .get(cursor..)
            .map_or(0, |rest| rest.iter().take_while(|&&c| c != '_').count())
    } else {
        chars.len().saturating_sub(cursor)
    };
    for width in (2..=max_span.min(8)).rev() {
        let candidate: String = chars.iter().skip(cursor).take(width).collect();
        if let Some(id) = first_id(map, &candidate) {
            return Some((width, id));
        }
        if let Some(pua_ch) = crate::phonemize::token_to_pua(&candidate) {
            if let Some(id) = resolve_multilingual_char_id(map, pua_ch) {
                return Some((width, id));
            }
        }
    }
    resolve_multilingual_char_id(map, ch).map(|id| (1, id))
}

fn encode_preframed_multilingual(
    map: &PhonemeIdMap,
    chars: &[char],
    bos_id: i64,
    eos_id: i64,
) -> Vec<i64> {
    let ends_with_eos = chars.len() > 1
        && chars
            .last()
            .is_some_and(|&c| matches!(c, '$' | '?' | '\u{E016}' | '\u{E017}' | '\u{E018}'));
    let body_end = if ends_with_eos {
        chars.len().saturating_sub(1)
    } else {
        chars.len()
    };
    let body = chars.get(1..body_end).unwrap_or(&[]);
    let mut ids = Vec::with_capacity(chars.len() + 1);
    ids.push(lookup_char_id(map, '^').unwrap_or(bos_id));
    let mut cursor = 0;
    while cursor < body.len() {
        if let Some((width, id)) = match_multilingual_token(map, body, cursor, true) {
            ids.push(id);
            cursor += width;
        } else {
            if let Some(&ch) = body.get(cursor) {
                tracing::warn!(
                    target: "dengjen_tts_piper::config",
                    phoneme = %ch.escape_unicode(),
                    "dropping a phoneme the voice cannot encode"
                );
            }
            cursor += 1;
        }
    }
    let tail_id = if ends_with_eos {
        chars
            .last()
            .and_then(|&c| resolve_multilingual_char_id(map, c))
            .unwrap_or(eos_id)
    } else {
        eos_id
    };
    ids.push(tail_id);
    ids
}

/// Encodes a Piper-Plus `multilingual` phoneme string into VITS input IDs.
///
/// Pre-framed strings starting with `^` (as emitted by `Multilingual::phonemize`) are encoded
/// symbol-for-symbol so inline `[a1, a2, a3]` prosody rows remain 1-to-1 aligned; unframed raw
/// IPA/PUA strings are wrapped with `[BOS, PAD, id, PAD, ..., EOS]` (skipping duplicate `PAD`s).
pub(crate) fn encode_multilingual(
    map: &PhonemeIdMap,
    phonemes: &str,
    tokens: TokenIds,
) -> Vec<i64> {
    let TokenIds { pad, bos, eos } = tokens;
    let phonemes = crate::phonemize::strip_inline_prosody(phonemes);
    let chars: Vec<char> = phonemes.chars().collect();
    if chars.first() == Some(&'^') {
        return encode_preframed_multilingual(map, &chars, bos, eos);
    }
    let mut ids = Vec::with_capacity(chars.len() * 2 + 3);
    ids.extend_from_slice(&[bos, pad]);
    let mut cursor = 0;
    while cursor < chars.len() {
        if let Some((width, id)) = match_multilingual_token(map, &chars, cursor, false) {
            ids.push(id);
            if id != pad {
                ids.push(pad);
            }
            cursor += width;
        } else {
            cursor += 1;
        }
    }
    ids.push(eos);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKENS: TokenIds = TokenIds {
        pad: 3,
        bos: 1,
        eos: 2,
    };

    fn map_of(entries: &[(&str, i64)]) -> PhonemeIdMap {
        entries
            .iter()
            .map(|&(symbol, id)| (symbol.to_string(), vec![id]))
            .collect()
    }

    fn single_char_phoneme_map() -> PhonemeIdMap {
        map_of(&[("^", 1), ("$", 2), ("_", 3), ("a", 4), ("b", 5)])
    }

    #[test]
    fn token_ids_are_read_from_the_phoneme_id_map() {
        let map = map_of(&[("_", 3), ("^", 1), ("$", 2)]);
        assert_eq!(TokenIds::from_map(&map).unwrap(), TOKENS);
    }

    #[test]
    fn token_ids_error_when_a_required_token_is_missing() {
        let map = map_of(&[("^", 1), ("$", 2)]);
        assert!(matches!(
            TokenIds::from_map(&map),
            Err(DengjenError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn token_ids_error_when_a_required_token_maps_to_an_empty_id_list() {
        let mut map = map_of(&[("^", 1), ("$", 2)]);
        map.insert("_".to_string(), vec![]);
        assert!(matches!(
            TokenIds::from_map(&map),
            Err(DengjenError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn input_ids_pad_after_bos_for_every_non_pinyin_phoneme_type() {
        let map = map_of(&[("a", 4)]);
        for phoneme_type in [
            PhonemeType::Espeak,
            PhonemeType::Text,
            PhonemeType::Hebrew,
            PhonemeType::Kurmanji,
        ] {
            assert_eq!(
                encode(phoneme_type, &map, "a", TOKENS),
                vec![1, 3, 4, 3, 2],
                "{phoneme_type:?}"
            );
        }
    }

    #[test]
    fn pinyin_input_ids_pad_only_after_tones_and_pauses() {
        let map = map_of(&[("n", 4), ("i", 5), ("3", 6), ("\u{FF0C}", 7), (" ", 8)]);
        assert_eq!(
            encode(PhonemeType::Pinyin, &map, "ni3\u{FF0C} ni3", TOKENS),
            vec![1, 4, 5, 6, 3, 7, 3, 8, 3, 4, 5, 6, 3, 2]
        );
    }

    #[test]
    fn input_ids_have_no_pad_after_bos_for_pinyin() {
        let map = map_of(&[("a", 4)]);
        assert_eq!(
            encode(PhonemeType::Pinyin, &map, "a", TOKENS),
            vec![1, 4, 2]
        );
    }

    #[test]
    fn input_ids_omit_inter_phoneme_pad_for_openjtalk() {
        let map = map_of(&[("a", 4)]);
        assert_eq!(
            encode(PhonemeType::Openjtalk, &map, "a", TOKENS),
            vec![1, 4, 2]
        );
    }

    #[test]
    fn map_phonemes_to_ids_wraps_with_bos_pad_and_eos() {
        let map = single_char_phoneme_map();
        let ids = map_phonemes_to_ids(&map, "ab", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 4, 3, 5, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_skips_unknown_chars() {
        let map = single_char_phoneme_map();
        let ids = map_phonemes_to_ids(&map, "azb", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 4, 3, 5, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_skips_an_entry_with_an_empty_id_list_instead_of_panicking() {
        let mut map = single_char_phoneme_map();
        map.insert("z".to_string(), vec![]);
        let ids = map_phonemes_to_ids(&map, "azb", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 4, 3, 5, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_greedily_matches_multi_char_cluster_over_single_chars() {
        let mut map = single_char_phoneme_map();
        map.insert("aɪ".to_string(), vec![161]);
        map.insert("ɪ".to_string(), vec![99]);
        let ids = map_phonemes_to_ids(&map, "aɪ", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 161, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_matches_correctly_when_key_lengths_vary_by_starting_character() {
        let map = map_of(&[("aaaaaaaaaa", 1), ("b", 2), ("ba", 3)]);
        let ids = map_phonemes_to_ids(&map, "ba", 0, 100, 200);

        assert_eq!(ids, vec![100, 0, 3, 0, 200]);
    }

    #[test]
    fn encode_openjtalk_preserves_inline_markers_and_applies_v1_vocab_fallbacks() {
        let v10_map = map_of(&[
            ("_", 0),
            ("^", 1),
            ("$", 2),
            ("?", 3),
            ("[", 5),
            ("k", 20),
            ("o", 11),
            ("N", 17),
            ("u", 9),
        ]);
        // ^ k [ o N_ng U ?!  ->  [1, 20, 5, 11, 17, 9, 3] with no inter-phoneme PAD (0)
        let ids = encode_openjtalk(&v10_map, "^k[o\u{E01B}U\u{E016}", 1, 2);
        assert_eq!(ids, vec![1, 20, 5, 11, 17, 9, 3]);

        // Bare phoneme string without ^ / $ gets wrapped in bos_id and eos_id
        assert_eq!(encode_openjtalk(&v10_map, "ko", 1, 2), vec![1, 20, 11, 2]);
    }

    #[test]
    fn encode_multilingual_handles_preframed_prosody_and_unframed_raw_ipa() {
        let map = map_of(&[
            ("_", 0),
            ("^", 1),
            ("$", 2),
            ("?", 3),
            ("b", 10),
            ("ˈ", 11),
            ("ɔɪ", 12),
            ("\u{E054}", 13),
        ]);
        let tokens = TokenIds {
            pad: 0,
            bos: 1,
            eos: 2,
        };
        // Pre-framed PUA v2 `\u{E062}` resolves to raw v1 alias `"ɔɪ"` (12) without shifting PADs.
        assert_eq!(
            encode_multilingual(
                &map,
                "^_b_ˈ_\u{E062}_?\t0,0,0;0,0,0;0,0,3;0,0,0;0,2,3;0,0,0;0,2,3;0,0,0;0,0,0",
                tokens
            ),
            vec![1, 0, 10, 0, 11, 0, 12, 0, 3]
        );
        // Unframed raw IPA `tʃ` resolves via PUA `\u{E054}` (13) and gets `[BOS, PAD, ..., EOS]`.
        assert_eq!(
            encode_multilingual(&map, "tʃb", tokens),
            vec![1, 0, 13, 0, 10, 0, 2]
        );
    }
}
