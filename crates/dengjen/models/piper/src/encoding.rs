//! Encoding of phonemes to a voice's token IDs.

use crate::config::PhonemeType;
use dengjen_tts_core::{DengjenError, DengjenResult};
use std::collections::{BTreeSet, HashMap};

pub(crate) type PhonemeIdMap = HashMap<String, Vec<i64>>;

const PAD: &str = "_";
const BOS: &str = "^";
const EOS: &str = "$";

fn is_reserved(symbol: &str) -> bool {
    [PAD, BOS, EOS].contains(&symbol)
}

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
        // Upstream Piper's pinyin layout has no PAD after BOS and pads whole syllables.
        PhonemeType::Pinyin => encode_padded(&[bos], map, phonemes, tokens, ends_pinyin_group),
        PhonemeType::Espeak
        | PhonemeType::Edeng
        | PhonemeType::Text
        | PhonemeType::Hebrew
        | PhonemeType::Kurmanji => encode_padded(&[bos, pad], map, phonemes, tokens, |_| true),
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

/// The first character of a phoneme request that the voice refuses, not counting spaces: one that
/// [`encode`] has no token for, or a PAD, BOS or EOS symbol. An OpenJTalk voice reads those three
/// as markers, and refuses a tab, because its encoder reads the text after a tab as prosody.
pub(crate) fn unknown_symbol(
    phoneme_type: PhonemeType,
    map: &PhonemeIdMap,
    phonemes: &str,
) -> Option<char> {
    match phoneme_type {
        PhonemeType::Openjtalk => unknown_openjtalk_symbol(map, phonemes),
        _ => SymbolMatcher::new(map).first_unmatched(phonemes),
    }
}

fn unknown_openjtalk_symbol(map: &PhonemeIdMap, phonemes: &str) -> Option<char> {
    let body = phonemes.strip_prefix('^').unwrap_or(phonemes);
    let body = split_sentence_end(body).map_or(body, |(body, _)| body);
    body.chars()
        .find(|&ch| ch == '\t' || (ch != ' ' && resolve_openjtalk_symbol(map, ch).is_none()))
}

/// The symbols that [`unknown_symbol`] accepts on their own, sorted, without PAD, BOS and EOS. An
/// OpenJTalk voice reads one character at a time and also accepts characters it has fallbacks for.
pub(crate) fn sound_set(phoneme_type: PhonemeType, map: &PhonemeIdMap) -> Vec<String> {
    let symbols: BTreeSet<String> = match phoneme_type {
        PhonemeType::Openjtalk => openjtalk_symbols(map),
        _ => map
            .keys()
            .filter(|symbol| !symbol.is_empty() && first_id(map, symbol).is_some())
            .cloned()
            .collect(),
    };
    symbols
        .into_iter()
        .filter(|symbol| !is_reserved(symbol))
        .collect()
}

fn openjtalk_symbols(map: &PhonemeIdMap) -> BTreeSet<String> {
    let single_chars = map.keys().filter_map(|symbol| {
        let mut chars = symbol.chars();
        chars.next().filter(|_| chars.next().is_none())
    });
    single_chars
        .chain(OPENJTALK_FALLBACK_CHARS)
        .filter(|&ch| ch != '\t' && resolve_openjtalk_symbol(map, ch).is_some())
        .map(String::from)
        .collect()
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

    fn first_unmatched(&self, text: &str) -> Option<char> {
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let width = match self.longest_match(rest) {
                Some((symbol, _)) if !is_reserved(symbol) => symbol.len(),
                None if first == ' ' => first.len_utf8(),
                _ => return Some(first),
            };
            rest = rest.get(width..).unwrap_or_default();
        }
        None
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

/// Every character that [`resolve_openjtalk_symbol`] can resolve to another symbol.
const OPENJTALK_FALLBACK_CHARS: [char; 13] = [
    '\u{E019}', '\u{E01A}', '\u{E01B}', '\u{E01C}', '\u{E016}', '\u{E017}', '\u{E018}', '?', 'A',
    'I', 'U', 'E', 'O',
];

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
    fn a_symbol_outside_the_map_is_reported_and_spaces_are_not() {
        let map = map_of(&[("a", 4), ("tʃ", 6)]);
        let unknown = |phonemes| unknown_symbol(PhonemeType::Kurmanji, &map, phonemes);
        assert_eq!(unknown("a tʃa"), None);
        assert_eq!(unknown("a ʃa"), Some('ʃ'));
    }

    #[test]
    fn a_longer_symbol_that_starts_with_a_reserved_one_is_known() {
        let map = map_of(&[("_", 3), ("_a", 4)]);
        let unknown = |phonemes| unknown_symbol(PhonemeType::Espeak, &map, phonemes);
        assert_eq!(unknown("_a _a"), None);
        assert_eq!(unknown("_a_"), Some('_'));
        assert_eq!(sound_set(PhonemeType::Espeak, &map), ["_a"]);
    }

    #[test]
    fn openjtalk_markers_and_fallbacks_are_known() {
        let map = map_of(&[("k", 20), ("o", 11), ("N", 17)]);
        let unknown = |phonemes| unknown_symbol(PhonemeType::Openjtalk, &map, phonemes);
        assert_eq!(unknown("^kO\u{E01B}$"), None);
        assert_eq!(unknown("kz"), Some('z'));
    }

    #[test]
    fn a_sound_set_is_sorted_and_skips_reserved_and_idless_symbols() {
        let mut map = map_of(&[("^", 1), ("$", 2), ("_", 3), ("tʃ", 4), (" ", 5), (".", 6)]);
        map.insert("x".to_string(), Vec::new());
        map.insert(String::new(), vec![7]);
        assert_eq!(sound_set(PhonemeType::Espeak, &map), [" ", ".", "tʃ"]);
    }

    #[test]
    fn an_openjtalk_sound_set_holds_the_characters_the_voice_accepts() {
        let map = map_of(&[("^", 1), ("$", 2), ("_", 3), ("N", 4), ("a", 5), ("cl", 6)]);
        let symbols = sound_set(PhonemeType::Openjtalk, &map);
        assert_eq!(
            symbols,
            [
                "?", "A", "N", "a", "\u{E016}", "\u{E017}", "\u{E018}", "\u{E019}", "\u{E01A}",
                "\u{E01B}", "\u{E01C}"
            ]
        );
        for symbol in &symbols {
            let unknown = unknown_symbol(PhonemeType::Openjtalk, &map, symbol);
            assert_eq!(unknown, None, "{symbol:?}");
        }
    }

    fn chars_resolved_by_fallback(map: &PhonemeIdMap) -> Vec<char> {
        ('\0'..=char::MAX)
            .filter(|&ch| resolve_openjtalk_symbol(map, ch).is_some())
            .filter(|ch| !map.contains_key(&ch.to_string()))
            .collect()
    }

    #[test]
    fn the_fallback_chars_are_those_that_resolve_to_another_symbol() {
        // One map per target: `?` is both a target and a character that falls back to `$`.
        let resolved: BTreeSet<char> = ["N", "?", "$", "a", "i", "u", "e", "o"]
            .iter()
            .flat_map(|&target| chars_resolved_by_fallback(&map_of(&[(target, 1)])))
            .collect();
        assert_eq!(resolved, BTreeSet::from(OPENJTALK_FALLBACK_CHARS));
    }

    #[test]
    fn openjtalk_refuses_a_tab() {
        let map = map_of(&[("k", 20), ("o", 11), ("\t", 30)]);
        let unknown = |phonemes| unknown_symbol(PhonemeType::Openjtalk, &map, phonemes);
        assert_eq!(unknown("ko\tʘ"), Some('\t'));
        assert_eq!(unknown("ko\tko"), Some('\t'));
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
            PhonemeType::Edeng,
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
}
