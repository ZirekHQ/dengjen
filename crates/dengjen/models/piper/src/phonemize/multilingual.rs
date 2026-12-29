//! Six-language (`ja`, `en`, `zh`, `es`, `fr`, `pt`) Piper-Plus `multilingual` phonemization.
//!
//! Segments mixed- or single-language text by Unicode script (using the voice's configured primary
//! language for Latin script and Kanji-only Japanese utterances), delegates each segment to the
//! workspace's `jpreprocess`, `dengjen-pinyin-phonemizer`, or `dengjen-phonemizer` engines, maps
//! multi-character phonemes to canonical Piper-Plus PUA codepoints (`U+E000..=U+E064`), and frames
//! each sentence with `[BOS, PAD, p_1, PAD, ..., EOS]` and aligned `[a1, a2, a3]` prosody.

use super::openjtalk::{format_sentence_output, Openjtalk};
use super::pinyin::Pinyin;
use super::pua::token_to_pua;
use crate::config::{ModelConfig, MultilingualLanguage, PhonemeType};
use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
use std::collections::HashMap;

pub(crate) type TokenProsody = (String, [i64; 3]);

fn strip_control_chars(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

pub(crate) fn map_has_symbol(phoneme_id_map: &HashMap<String, Vec<i64>>, sym: &str) -> bool {
    phoneme_id_map.is_empty() || phoneme_id_map.get(sym).is_some_and(|ids| !ids.is_empty())
}

pub(crate) fn unmapped_symbol_error(sym: &str) -> DengjenError {
    DengjenError::PhonemizationError(format!(
        "Voice `phoneme_id_map` has no entry for phoneme `{sym}`"
    ))
}

fn is_cjk_punctuation(cp: u32) -> bool {
    (0x3000..=0x303F).contains(&cp)
        || (0xFF00..=0xFF20).contains(&cp)
        || (0xFF3B..=0xFF40).contains(&cp)
        || (0xFF5B..=0xFF64).contains(&cp)
        || (0xFFE0..=0xFFEF).contains(&cp)
}

/// Rewrites CJK punctuation and fullwidth ASCII characters in Latin-script segments to ASCII so
/// downstream Latin phonemizers preserve word boundaries and letters (e.g. `"Hello，world。"` ->
/// `"Hello,world."`).
pub(crate) fn normalize_cjk_punctuation_for_latin(text: &str) -> String {
    let needs_fold = |cp: u32| (0xFF01..=0xFF5E).contains(&cp) || is_cjk_punctuation(cp);
    if !text.chars().any(|ch| needs_fold(u32::from(ch))) {
        return text.to_string();
    }
    text.chars()
        .map(|ch| {
            let cp = u32::from(ch);
            if (0xFF01..=0xFF5E).contains(&cp) {
                char::from_u32(cp - 0xFEE0).unwrap_or(' ')
            } else if !is_cjk_punctuation(cp) {
                ch
            } else {
                match cp {
                    0x3001 | 0xFF64 => ',',
                    0x3002 | 0xFF61 => '.',
                    _ => ' ',
                }
            }
        })
        .collect()
}

fn is_kana(cp: u32) -> bool {
    ((0x3040..=0x30FF).contains(&cp) && !matches!(cp, 0x30A0 | 0x30FB))
        || (0x31F0..=0x31FF).contains(&cp)
        || (0xFF66..=0xFF9F).contains(&cp)
}

fn is_cjk_ideograph(cp: u32) -> bool {
    (0x3400..=0x4DBF).contains(&cp)
        || (0x4E00..=0x9FFF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
}

fn is_latin_letter(ch: char) -> bool {
    let cp = u32::from(ch);
    ch.is_ascii_alphabetic()
        || (0x00C0..=0x00D6).contains(&cp)
        || (0x00D8..=0x00F6).contains(&cp)
        || (0x00F8..=0x024F).contains(&cp)
        || (0xFF21..=0xFF3A).contains(&cp)
        || (0xFF41..=0xFF5A).contains(&cp)
}

fn has_kana(text: &str) -> bool {
    text.chars().any(|ch| is_kana(u32::from(ch)))
}

fn default_latin_language(
    primary: MultilingualLanguage,
    available: &[MultilingualLanguage],
) -> Option<MultilingualLanguage> {
    if primary.is_latin() {
        return Some(primary);
    }
    if available.contains(&MultilingualLanguage::En) {
        return Some(MultilingualLanguage::En);
    }
    available.iter().copied().find(|lang| lang.is_latin())
}

fn detect_char_language(
    ch: char,
    context_has_kana: bool,
    primary: MultilingualLanguage,
    available: &[MultilingualLanguage],
    default_latin: Option<MultilingualLanguage>,
) -> Option<MultilingualLanguage> {
    let cp = u32::from(ch);
    if is_kana(cp) {
        return available
            .contains(&MultilingualLanguage::Ja)
            .then_some(MultilingualLanguage::Ja);
    }
    if is_cjk_ideograph(cp) {
        let has_ja = available.contains(&MultilingualLanguage::Ja);
        let has_zh = available.contains(&MultilingualLanguage::Zh);
        if has_ja && (context_has_kana || primary == MultilingualLanguage::Ja || !has_zh) {
            return Some(MultilingualLanguage::Ja);
        }
        return has_zh.then_some(MultilingualLanguage::Zh);
    }
    if is_cjk_punctuation(cp) {
        return None;
    }
    if is_latin_letter(ch) {
        return default_latin;
    }
    None
}

fn is_number_prefix_sign(ch: char) -> bool {
    matches!(ch, '+' | '-' | '＋' | '－' | '¥' | '￥')
}

fn is_internal_numeric_sep(chars: &[(usize, char)], idx: usize, ch: char) -> bool {
    if !matches!(ch, '.' | '．' | ',') {
        return false;
    }
    let prev = idx
        .checked_sub(2)
        .and_then(|p| chars.get(p))
        .map(|&(_, c)| c);
    prev.is_some_and(is_decimal_digit) || (ch != ',' && prev.is_some_and(is_number_prefix_sign))
}

fn split_trailing_cjk_number(buf: &str) -> Option<(&str, &str)> {
    let chars: Vec<(usize, char)> = buf.char_indices().collect();
    if !chars.last().is_some_and(|&(_, c)| is_decimal_digit(c)) {
        return None;
    }
    let mut idx = chars.len();
    while let Some(&(_, ch)) = idx.checked_sub(1).and_then(|p| chars.get(p)) {
        if is_decimal_digit(ch) || is_internal_numeric_sep(&chars, idx, ch) {
            idx -= 1;
        } else {
            break;
        }
    }
    while idx
        .checked_sub(1)
        .and_then(|p| chars.get(p))
        .is_some_and(|&(_, c)| is_number_prefix_sign(c))
    {
        idx -= 1;
    }
    if idx
        .checked_sub(1)
        .and_then(|p| chars.get(p))
        .is_some_and(|&(_, c)| is_latin_letter(c))
    {
        return None;
    }
    let split_byte = chars.get(idx).map(|&(b, _)| b)?;
    Some((buf.get(..split_byte)?, buf.get(split_byte..)?))
}

fn flush_segment_transition(
    segments: &mut Vec<(MultilingualLanguage, String)>,
    prev: MultilingualLanguage,
    next: MultilingualLanguage,
    current_buf: &mut String,
) {
    if prev.is_latin() && matches!(next, MultilingualLanguage::Ja | MultilingualLanguage::Zh) {
        if let Some((head, num_tail)) = split_trailing_cjk_number(current_buf) {
            let kept_num = num_tail.to_string();
            if !head.is_empty() {
                segments.push((prev, head.to_string()));
            }
            *current_buf = kept_num;
            return;
        }
    }
    segments.push((prev, std::mem::take(current_buf)));
}

/// Splits a sentence into `(MultilingualLanguage, segment_text)` runs by Unicode script.
pub(crate) fn segment_sentence(
    text: &str,
    primary: MultilingualLanguage,
    available: &[MultilingualLanguage],
) -> Vec<(MultilingualLanguage, String)> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let context_has_kana = has_kana(text);
    let default_latin = default_latin_language(primary, available);
    let mut segments = Vec::new();
    let mut current_lang: Option<MultilingualLanguage> = None;
    let mut current_buf = String::new();

    for ch in text.chars() {
        let detected =
            detect_char_language(ch, context_has_kana, primary, available, default_latin);
        if let (Some(prev), Some(next)) = (current_lang, detected) {
            if prev != next {
                flush_segment_transition(&mut segments, prev, next, &mut current_buf);
            }
        }
        if detected.is_some() {
            current_lang = detected;
        }
        current_buf.push(ch);
    }
    if let Some(lang) = current_lang {
        if !current_buf.is_empty() {
            segments.push((lang, current_buf));
        }
    } else {
        segments.push((primary, current_buf));
    }
    segments
}

const TITLE_ABBREVS: &[&str] = &[
    "mr", "mrs", "ms", "mx", "dr", "dra", "drs", "prof", "sr", "sra", "srta", "jr", "st", "ste",
    "mt", "vs", "mme", "mmes", "mlle", "mlles", "mgr", "lt", "sgt", "cpl", "supt", "cf", "approx",
];

const HONORIFIC_ABBREVS: &[&str] = &[
    "gen", "col", "rep", "rev", "hon", "maj", "capt", "gov", "sen", "pres",
];

const NUMBER_ABBREVS: &[&str] = &[
    "no", "nos", "art", "sec", "vol", "vols", "ch", "fig", "figs", "pp", "ca", "ft",
];

const CONTEXT_ABBREVS: &[&str] = &[
    "etc", "inc", "ltd", "corp", "co", "dept", "est", "ave", "blvd", "rd", "jan", "feb", "mar",
    "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
];

/// Nouns followed by a single-letter label (`Plan B.`, `Vitamin C.`, `Option A.`), never a
/// personal initial.
const LETTERED_LABEL_NOUNS: &[&str] = &[
    "answer",
    "appendix",
    "band",
    "block",
    "building",
    "category",
    "channel",
    "chart",
    "choice",
    "class",
    "column",
    "deck",
    "disk",
    "drive",
    "exhibit",
    "figure",
    "form",
    "gate",
    "grade",
    "group",
    "hall",
    "hepatitis",
    "item",
    "level",
    "line",
    "lot",
    "mode",
    "model",
    "option",
    "part",
    "phase",
    "plan",
    "platform",
    "point",
    "room",
    "row",
    "schedule",
    "section",
    "series",
    "set",
    "side",
    "stage",
    "step",
    "table",
    "team",
    "terminal",
    "tier",
    "track",
    "type",
    "unit",
    "version",
    "vitamin",
    "ward",
    "wing",
    "zone",
];

/// Common capitalized sentence-opening function and transition words that are not surnames after
/// a lone capital letter (`Pick Plan B. Then we leave.`, `Vitamin C. Next`).
const SENTENCE_STARTERS: &[&str] = &[
    "about",
    "across",
    "after",
    "against",
    "agora",
    "ahora",
    "all",
    "allí",
    "alors",
    "also",
    "although",
    "among",
    "and",
    "another",
    "any",
    "après",
    "aquí",
    "are",
    "around",
    "as",
    "at",
    "avant",
    "be",
    "because",
    "been",
    "before",
    "between",
    "both",
    "but",
    "by",
    "can",
    "car",
    "ce",
    "ces",
    "cet",
    "cette",
    "check",
    "choose",
    "could",
    "dans",
    "depois",
    "des",
    "después",
    "did",
    "do",
    "does",
    "don",
    "donc",
    "during",
    "each",
    "either",
    "el",
    "elle",
    "elles",
    "ensuite",
    "entonces",
    "então",
    "esa",
    "ese",
    "esta",
    "estas",
    "este",
    "estos",
    "et",
    "every",
    "few",
    "finally",
    "first",
    "for",
    "from",
    "furthermore",
    "had",
    "has",
    "have",
    "he",
    "hence",
    "her",
    "here",
    "his",
    "how",
    "however",
    "if",
    "il",
    "ils",
    "in",
    "instead",
    "into",
    "is",
    "it",
    "its",
    "keep",
    "la",
    "las",
    "lastly",
    "later",
    "le",
    "les",
    "let",
    "los",
    "luego",
    "mais",
    "make",
    "many",
    "mas",
    "may",
    "meanwhile",
    "might",
    "moreover",
    "most",
    "must",
    "neither",
    "nevertheless",
    "next",
    "no",
    "none",
    "nonetheless",
    "nor",
    "note",
    "nous",
    "now",
    "on",
    "once",
    "one",
    "onto",
    "or",
    "os",
    "other",
    "otherwise",
    "ou",
    "our",
    "over",
    "pero",
    "pick",
    "please",
    "pour",
    "puis",
    "sans",
    "second",
    "see",
    "shall",
    "she",
    "should",
    "sin",
    "since",
    "so",
    "some",
    "soon",
    "still",
    "such",
    "sur",
    "take",
    "that",
    "the",
    "their",
    "then",
    "there",
    "therefore",
    "these",
    "they",
    "third",
    "this",
    "those",
    "though",
    "through",
    "thus",
    "to",
    "today",
    "tomorrow",
    "too",
    "try",
    "um",
    "uma",
    "un",
    "una",
    "unas",
    "under",
    "une",
    "unless",
    "unos",
    "until",
    "upon",
    "use",
    "vous",
    "was",
    "we",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "why",
    "will",
    "with",
    "within",
    "without",
    "would",
    "yesterday",
    "yet",
    "you",
    "your",
];

fn matches_known_abbreviation(token: &str, lower: &str, next_word_ch: char) -> bool {
    if lower.contains('.')
        && lower
            .split('.')
            .all(|p| (1..=3).contains(&p.chars().count()))
    {
        return matches!(lower, "e.g" | "i.e" | "c.f" | "q.v" | "viz")
            || next_word_ch.is_lowercase()
            || is_decimal_digit(next_word_ch);
    }
    if TITLE_ABBREVS.contains(&lower) {
        return next_word_ch.is_alphanumeric();
    }
    if HONORIFIC_ABBREVS.contains(&lower) {
        return (token.chars().next().is_some_and(char::is_uppercase)
            && next_word_ch.is_uppercase())
            || is_decimal_digit(next_word_ch);
    }
    if NUMBER_ABBREVS.contains(&lower) {
        return is_decimal_digit(next_word_ch);
    }
    if CONTEXT_ABBREVS.contains(&lower) {
        return next_word_ch.is_lowercase() || is_decimal_digit(next_word_ch);
    }
    false
}

/// Extracts `(word, trailing_char)` from the start of `after` after horizontal whitespace.
fn leading_word_after_space(after: &str) -> Option<(&str, Option<char>)> {
    let trimmed = after.trim_start_matches(|c: char| c != '\n' && c.is_whitespace());
    if trimmed.is_empty() || trimmed.starts_with('\n') {
        return None;
    }
    let word_bytes: usize = trimmed
        .chars()
        .take_while(|&c| is_latin_letter(c))
        .map(char::len_utf8)
        .sum();
    if word_bytes == 0 {
        return None;
    }
    let word = trimmed.get(..word_bytes)?;
    let next_ch = trimmed.get(word_bytes..)?.chars().next();
    Some((word, next_ch))
}

/// Inspects the token immediately before a lone capital letter on the same line: returns
/// `(preceded_by_initial, preceded_by_label_noun)`.
fn classify_word_before_capital(before_capital: &str) -> (bool, bool) {
    let trimmed = before_capital.trim_end_matches(|c: char| c != '\n' && c.is_whitespace());
    let had_dot = trimmed.ends_with('.');
    let stem = trimmed.strip_suffix('.').unwrap_or(trimmed);
    let word_bytes: usize = stem
        .chars()
        .rev()
        .take_while(|&c| is_latin_letter(c))
        .map(char::len_utf8)
        .sum();
    if word_bytes == 0 {
        return (false, false);
    }
    let word = stem
        .get(stem.len().saturating_sub(word_bytes)..)
        .unwrap_or("");
    let is_initial =
        had_dot && word.chars().count() == 1 && word.chars().next().is_some_and(char::is_uppercase);
    let is_label = !had_dot && LETTERED_LABEL_NOUNS.contains(&word.to_lowercase().as_str());
    (is_initial, is_label)
}

fn looks_like_capitalized_name(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_uppercase()
        && chars.any(char::is_lowercase)
        && !SENTENCE_STARTERS.contains(&word.to_lowercase().as_str())
}

/// Treats a lone capital letter (`J. R. R. Tolkien`, `John F. Kennedy`, `M. Dupont`) as an initial
/// only when another initial or a capitalized proper name follows and it is not a lettered label
/// (`Plan B.`, `Vitamin C.`).
fn is_lone_capital_initial(before_token: &str, token: &str, after_dot: &str) -> bool {
    if !token.chars().next().is_some_and(char::is_uppercase) {
        return false;
    }
    let (prev_is_initial, prev_is_label) = classify_word_before_capital(before_token);
    if prev_is_label {
        return false;
    }
    let Some((next_word, after_next)) = leading_word_after_space(after_dot) else {
        return false;
    };
    let next_is_initial = next_word.chars().count() == 1
        && next_word.chars().next().is_some_and(char::is_uppercase)
        && after_next == Some('.');
    if token == "I" {
        return prev_is_initial || next_is_initial;
    }
    next_is_initial || looks_like_capitalized_name(next_word)
}

fn is_non_terminal_period(text: &str, dot_idx: usize) -> bool {
    let after = text.get(dot_idx + 1..).unwrap_or("");
    let Some(next_word_ch) = after
        .chars()
        .take_while(|&c| c != '\n')
        .find(|c| !c.is_whitespace())
    else {
        return false;
    };
    let before = text.get(..dot_idx).unwrap_or("");
    let token_bytes: usize = before
        .chars()
        .rev()
        .take_while(|&c| is_latin_letter(c) || c == '.')
        .map(char::len_utf8)
        .sum();
    let token_start = before.len().saturating_sub(token_bytes);
    let raw_token = before.get(token_start..).unwrap_or("");
    let token = raw_token.trim_start_matches('.');
    if token.is_empty() {
        return false;
    }
    if token.chars().count() == 1 {
        let before_token = before.get(..token_start).unwrap_or("");
        return is_lone_capital_initial(before_token, token, after);
    }
    let lower = token.to_lowercase();
    if token.split('.').all(|part| {
        part.chars().count() == 1 && part.chars().next().is_some_and(char::is_uppercase)
    }) && leading_word_after_space(after).is_some_and(|(w, next_ch)| {
        (w.chars().count() == 1
            && w.chars().next().is_some_and(char::is_uppercase)
            && next_ch == Some('.'))
            || looks_like_capitalized_name(w)
    }) {
        return true;
    }
    matches_known_abbreviation(token, &lower, next_word_ch)
}

fn is_decimal_digit(ch: char) -> bool {
    ch.is_ascii_digit() || ('\u{FF10}'..='\u{FF19}').contains(&ch)
}

fn is_sentence_closer(ch: char) -> bool {
    matches!(
        ch,
        '。' | '！' | '？' | '!' | '?' | '~' | '～' | '〜' | '"' | '\'' | ')' | '）' | '」' | '』'
    )
}

fn terminates_sentence(text: &str, idx: usize, ch: char, next_ch: Option<char>) -> bool {
    if matches!(ch, '。' | '！' | '？' | '!' | '?') {
        return true;
    }
    if ch == '．' {
        return !next_ch.is_some_and(is_decimal_digit);
    }
    if ch == '.' && next_ch.is_none_or(|c| c.is_whitespace() || is_sentence_closer(c)) {
        return !(next_ch.is_some_and(char::is_whitespace) && is_non_terminal_period(text, idx));
    }
    false
}

fn push_trimmed_slice<'a>(sentences: &mut Vec<&'a str>, text: &'a str, start: usize, end: usize) {
    if let Some(slice) = text
        .get(start..end)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sentences.push(slice);
    }
}

fn consume_sentence_closers(
    iter: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    mut end: usize,
) -> usize {
    while let Some(&(next_idx, follow)) = iter.peek() {
        if matches!(follow, '.' | '．') || is_sentence_closer(follow) {
            end = next_idx + follow.len_utf8();
            iter.next();
        } else {
            break;
        }
    }
    end
}

/// Splits text into sentences while preserving decimals (such as `3.14`) and compound trailing
/// Japanese question markers (`?!`, `！？`, `?.`, `?~`).
pub(crate) fn split_multilingual_sentences(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut start = 0usize;
    let mut iter = text.char_indices().peekable();

    while let Some((idx, ch)) = iter.next() {
        if ch == '\n' {
            let end = idx + ch.len_utf8();
            push_trimmed_slice(&mut sentences, text, start, end);
            start = end;
            continue;
        }
        if terminates_sentence(text, idx, ch, iter.peek().map(|&(_, c)| c)) {
            let end = consume_sentence_closers(&mut iter, idx + ch.len_utf8());
            push_trimmed_slice(&mut sentences, text, start, end);
            start = end;
        }
    }
    push_trimmed_slice(&mut sentences, text, start, text.len());
    sentences
}

fn resolve_eos_symbol(
    eos_marker: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
) -> DengjenResult<String> {
    if let Some(pua_ch) = token_to_pua(eos_marker) {
        let mut buf = [0_u8; 4];
        let pua_str = pua_ch.encode_utf8(&mut buf);
        if map_has_symbol(phoneme_id_map, pua_str) {
            return Ok(pua_str.to_string());
        }
        if map_has_symbol(phoneme_id_map, "?") {
            return Ok("?".to_string());
        }
    } else if eos_marker == "?" && map_has_symbol(phoneme_id_map, "?") {
        return Ok("?".to_string());
    }
    if map_has_symbol(phoneme_id_map, "$") {
        return Ok("$".to_string());
    }
    Err(unmapped_symbol_error("$"))
}

/// Frames interior `(symbol, [a1, a2, a3])` pairs as `^`, `_`, `s_1`, `_`, ..., `eos`, skipping
/// duplicate `_` padding after an existing `_` token.
pub(crate) fn frame_multilingual_sentence(
    tokens: &[TokenProsody],
    eos_marker: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    records_prosody: bool,
) -> DengjenResult<Option<String>> {
    if tokens.is_empty() {
        return Ok(None);
    }
    for required in ["^", "_"] {
        if !map_has_symbol(phoneme_id_map, required) {
            return Err(unmapped_symbol_error(required));
        }
    }
    let eos_sym = resolve_eos_symbol(eos_marker, phoneme_id_map)?;

    let mut framed = String::with_capacity(tokens.len() * 4 + 4);
    let mut prosody = Vec::with_capacity(tokens.len() * 2 + 3);
    framed.push('^');
    prosody.push([0, 0, 0]);
    framed.push('_');
    prosody.push([0, 0, 0]);

    for (sym, feat) in tokens {
        framed.push_str(sym);
        prosody.push(*feat);
        if sym != "_" {
            framed.push('_');
            prosody.push([0, 0, 0]);
        }
    }
    framed.push_str(&eos_sym);
    prosody.push([0, 0, 0]);

    Ok(Some(format_sentence_output(
        framed,
        &prosody,
        records_prosody,
    )))
}

#[cfg(any(test, feature = "pinyin"))]
pub(crate) mod zh {
    use super::{map_has_symbol, token_to_pua, unmapped_symbol_error, TokenProsody};
    use dengjen_tts_core::DengjenResult;
    use std::collections::HashMap;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum ZhRawUnit {
        Syllable {
            initial: String,
            finale: String,
            tone: u8,
        },
        Punct(char),
    }

    const INITIALS_ORDER: &[&str] = &[
        "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x",
        "r", "z", "c", "s",
    ];

    pub(crate) fn normalize_pinyin(raw: &str) -> String {
        let py = raw.replace('v', "\u{00FC}");
        if let Some(rest) = py.strip_prefix("yu") {
            return format!("\u{00FC}{rest}");
        }
        if let Some(rest) = py.strip_prefix('y') {
            return if rest.starts_with('i') {
                rest.to_string()
            } else {
                format!("i{rest}")
            };
        }
        if let Some(rest) = py.strip_prefix('w') {
            return if rest.starts_with('u') {
                rest.to_string()
            } else {
                format!("u{rest}")
            };
        }
        py
    }

    fn apply_third_tone_sandhi(syllables: &mut [(String, u8)]) {
        let mut cursor = 0;
        while cursor < syllables.len() {
            if syllables.get(cursor).is_none_or(|(_, t)| *t != 3) {
                cursor += 1;
                continue;
            }
            let run_start = cursor;
            while syllables.get(cursor).is_some_and(|(_, t)| *t == 3) {
                cursor += 1;
            }
            if cursor - run_start >= 2 {
                for idx in run_start..cursor.saturating_sub(1) {
                    if let Some(slot) = syllables.get_mut(idx) {
                        slot.1 = 2;
                    }
                }
            }
        }
    }

    fn rewrite_yi_or_bu_tone(syl: &str, tone: u8, next_tone: u8) -> u8 {
        if syl == "i" && tone == 1 {
            if next_tone == 4 {
                return 2;
            }
            if (1..=3).contains(&next_tone) {
                return 4;
            }
        } else if syl == "bu" && tone == 4 && next_tone == 4 {
            return 2;
        }
        tone
    }

    pub(crate) fn apply_tone_sandhi(syllables: &mut [(String, u8)]) {
        apply_third_tone_sandhi(syllables);
        for idx in 0..syllables.len().saturating_sub(1) {
            let next_tone = syllables.get(idx + 1).map_or(0, |(_, t)| *t);
            if let Some((syl, tone)) = syllables.get_mut(idx) {
                *tone = rewrite_yi_or_bu_tone(syl, *tone, next_tone);
            }
        }
    }

    fn split_normalized_pinyin(pinyin: &str) -> (&str, String) {
        for &init in INITIALS_ORDER {
            if let Some(rest) = pinyin.strip_prefix(init) {
                if rest == "i" && matches!(init, "zh" | "ch" | "sh" | "r") {
                    return (init, "-i_retroflex".to_string());
                }
                if rest == "i" && matches!(init, "z" | "c" | "s") {
                    return (init, "-i_alveolar".to_string());
                }
                if matches!(init, "j" | "q" | "x") {
                    if let Some(tail) = rest.strip_prefix('u') {
                        return (init, format!("\u{00FC}{tail}"));
                    }
                }
                return (init, rest.to_string());
            }
        }
        ("", pinyin.to_string())
    }

    fn initial_to_ipa(init: &str) -> Option<&'static str> {
        match init {
            "b" => Some("p"),
            "p" => Some("p\u{02B0}"),
            "m" => Some("m"),
            "f" => Some("f"),
            "d" => Some("t"),
            "t" => Some("t\u{02B0}"),
            "n" => Some("n"),
            "l" => Some("l"),
            "g" => Some("k"),
            "k" => Some("k\u{02B0}"),
            "h" => Some("x"),
            "j" => Some("t\u{0255}"),
            "q" => Some("t\u{0255}\u{02B0}"),
            "x" => Some("\u{0255}"),
            "zh" => Some("t\u{0282}"),
            "ch" => Some("t\u{0282}\u{02B0}"),
            "sh" => Some("\u{0282}"),
            "r" => Some("\u{027B}"),
            "z" => Some("ts"),
            "c" => Some("ts\u{02B0}"),
            "s" => Some("s"),
            _ => None,
        }
    }

    fn final_to_ipa(fin: &str) -> Option<&'static str> {
        match fin {
            "a" => Some("a"),
            "o" => Some("o"),
            "e" => Some("\u{0264}"),
            "i" => Some("i"),
            "u" => Some("u"),
            "\u{00FC}" | "v" => Some("y_vowel"),
            "ai" => Some("a\u{026A}"),
            "ei" => Some("e\u{026A}"),
            "ao" => Some("a\u{028A}"),
            "ou" => Some("o\u{028A}"),
            "an" => Some("an"),
            "en" => Some("\u{0259}n"),
            "ang" => Some("a\u{014B}"),
            "eng" => Some("\u{0259}\u{014B}"),
            "ong" => Some("u\u{014B}"),
            "er" => Some("\u{025A}"),
            "ia" => Some("ia"),
            "ie" => Some("i\u{025B}"),
            "iao" => Some("ia\u{028A}"),
            "iu" | "iou" => Some("iou"),
            "ian" => Some("i\u{025B}n"),
            "in" => Some("in"),
            "iang" => Some("ia\u{014B}"),
            "ing" => Some("i\u{014B}"),
            "iong" => Some("iu\u{014B}"),
            "ua" => Some("ua"),
            "uo" => Some("uo"),
            "uai" => Some("ua\u{026A}"),
            "ui" | "uei" => Some("ue\u{026A}"),
            "uan" => Some("uan"),
            "un" | "uen" => Some("u\u{0259}n"),
            "uang" => Some("ua\u{014B}"),
            "ueng" => Some("u\u{0259}\u{014B}"),
            "\u{00FC}e" | "ve" => Some("y\u{025B}"),
            "\u{00FC}an" | "van" => Some("y\u{025B}n"),
            "\u{00FC}n" | "vn" => Some("yn"),
            "-i_retroflex" => Some("\u{027B}\u{0329}"),
            "-i_alveolar" => Some("\u{0268}"),
            _ => None,
        }
    }

    fn tone_token(tone: u8) -> &'static str {
        match tone {
            1 => "tone1",
            2 => "tone2",
            3 => "tone3",
            4 => "tone4",
            _ => "tone5",
        }
    }

    fn push_resolved_zh_token(
        out: &mut Vec<TokenProsody>,
        ipa_token: &str,
        feat: [i64; 3],
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<()> {
        let mapped = token_to_pua(ipa_token)
            .map(|c| c.to_string())
            .unwrap_or_else(|| ipa_token.to_string());
        if map_has_symbol(phoneme_id_map, &mapped) {
            out.push((mapped, feat));
            return Ok(());
        }
        // Checkpoints built from the 173-symbol inventory omit `uəŋ` (`U+E041`) and encode it as `u` + `əŋ`.
        if ipa_token == "u\u{0259}\u{014B}"
            && map_has_symbol(phoneme_id_map, "u")
            && map_has_symbol(phoneme_id_map, "\u{E02F}")
        {
            out.push(("u".to_string(), feat));
            out.push(("\u{E02F}".to_string(), feat));
            return Ok(());
        }
        Err(unmapped_symbol_error(&mapped))
    }

    fn push_syllable_ipa(
        out: &mut Vec<TokenProsody>,
        normalized: &str,
        tone: u8,
        feat: [i64; 3],
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<()> {
        let (erhua_base, has_erhua) = match normalized.strip_suffix('r') {
            Some(base) if normalized != "er" && !base.is_empty() => (base, true),
            _ => (normalized, false),
        };
        let (init, fin) = split_normalized_pinyin(erhua_base);
        if let Some(ipa) = (!init.is_empty()).then(|| initial_to_ipa(init)).flatten() {
            push_resolved_zh_token(out, ipa, feat, phoneme_id_map)?;
        }
        if !fin.is_empty() {
            if let Some(ipa) = final_to_ipa(&fin) {
                push_resolved_zh_token(out, ipa, feat, phoneme_id_map)?;
            } else {
                for ch in fin.chars().filter(|c| c.is_alphabetic()) {
                    let mut buf = [0_u8; 4];
                    let single = ch.encode_utf8(&mut buf);
                    let ipa = final_to_ipa(single).unwrap_or(single);
                    push_resolved_zh_token(out, ipa, feat, phoneme_id_map)?;
                }
            }
        }
        if has_erhua && map_has_symbol(phoneme_id_map, "\u{025A}") {
            out.push(("\u{025A}".to_string(), feat));
        }
        push_resolved_zh_token(out, tone_token(tone), feat, phoneme_id_map)
    }

    fn map_zh_punct(ch: char) -> char {
        match ch {
            '\u{3002}' | '\u{2026}' => '.',
            '\u{FF0C}' | '\u{3001}' | '\u{2014}' => ',',
            '\u{FF01}' => '!',
            '\u{FF1F}' => '?',
            '\u{FF1B}' => ';',
            '\u{FF1A}' => ':',
            other => other,
        }
    }

    /// Converts a `PinyinToken::Passthrough` slice into optional punctuation units, rejecting
    /// unconverted Bopomofo or alphanumeric Mandarin readings instead of silently dropping them.
    pub(crate) fn passthrough_to_units(raw: &str) -> DengjenResult<Vec<ZhRawUnit>> {
        if raw.chars().any(char::is_alphanumeric) {
            return Err(dengjen_tts_core::DengjenError::PhonemizationError(format!(
                "Failed to convert Mandarin reading `{raw}` into Pinyin syllable components"
            )));
        }
        Ok(raw.chars().map(ZhRawUnit::Punct).collect())
    }

    /// Converts parsed Mandarin Pinyin syllable/punctuation units into Piper-Plus IPA/PUA tokens
    /// with tone sandhi and `[tone, syl_pos, word_len]` prosody triples.
    pub(crate) fn units_to_piper_plus(
        units: &[ZhRawUnit],
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Vec<TokenProsody>> {
        let mut out = Vec::with_capacity(units.len() * 3);
        let mut cursor = 0;
        while let Some(unit) = units.get(cursor) {
            match unit {
                ZhRawUnit::Punct(ch) => {
                    let mapped = map_zh_punct(*ch).to_string();
                    if !phoneme_id_map.is_empty() && map_has_symbol(phoneme_id_map, &mapped) {
                        out.push((mapped, [0, 0, 0]));
                    }
                    cursor += 1;
                }
                ZhRawUnit::Syllable { .. } => {
                    let mut group = Vec::new();
                    while let Some(ZhRawUnit::Syllable {
                        initial,
                        finale,
                        tone,
                    }) = units.get(cursor)
                    {
                        let raw = format!("{initial}{finale}");
                        let clamped = if (1..=5).contains(tone) { *tone } else { 5 };
                        group.push((normalize_pinyin(&raw), clamped));
                        cursor += 1;
                    }
                    apply_tone_sandhi(&mut group);
                    let word_len = group.len() as i64;
                    for (idx, (norm, tone)) in group.into_iter().enumerate() {
                        let feat = [i64::from(tone), (idx + 1) as i64, word_len];
                        push_syllable_ipa(&mut out, &norm, tone, feat, phoneme_id_map)?;
                    }
                }
            }
        }
        Ok(out)
    }
}

pub(crate) mod latin {
    use super::{map_has_symbol, unmapped_symbol_error, TokenProsody};
    use crate::config::MultilingualLanguage;
    use dengjen_tts_core::DengjenResult;
    use std::collections::HashMap;

    const MULTI_IPA_PATTERNS: &[(&str, &[&str])] = &[
        ("t\u{0283}", &["\u{E054}"]),
        ("d\u{0292}", &["\u{E055}"]),
        ("a\u{026A}", &["\u{E028}"]),
        ("e\u{026A}", &["\u{E029}"]),
        ("a\u{028A}", &["\u{E02A}"]),
        ("o\u{028A}", &["\u{E02B}"]),
        ("\u{0254}\u{026A}", &["\u{E062}", "\u{0254}\u{026A}"]),
        ("\u{025B}\u{0303}", &["\u{E056}"]),
        ("\u{0251}\u{0303}", &["\u{E057}"]),
        ("\u{0254}\u{0303}", &["\u{E058}"]),
        (
            "\u{0153}\u{0303}",
            &["\u{E063}", "\u{0153}\u{0303}", "\u{E056}"],
        ),
        (
            "\u{0250}\u{0303}",
            &["\u{E064}", "\u{0250}\u{0303}", "\u{00E3}"],
        ),
        ("a\u{0303}", &["\u{00E3}", "\u{E064}", "\u{0250}\u{0303}"]),
        ("e\u{0303}", &["\u{1EBD}", "\u{E056}"]),
        ("i\u{0303}", &["\u{0129}"]),
        ("\u{026A}\u{0303}", &["\u{0129}"]),
        ("o\u{0303}", &["\u{00F5}", "\u{E058}"]),
        ("u\u{0303}", &["\u{0169}"]),
        ("\u{028A}\u{0303}", &["\u{0169}"]),
    ];

    fn is_clause_punct(ch: char) -> bool {
        matches!(
            ch,
            ',' | '.'
                | ';'
                | ':'
                | '!'
                | '?'
                | '\''
                | '"'
                | '-'
                | '\u{00A1}'
                | '\u{00BF}'
                | '\u{2014}'
                | '\u{2013}'
                | '\u{2026}'
                | '\u{00AB}'
                | '\u{00BB}'
        )
    }

    fn pick_first_present<'a>(
        candidates: &[&'a str],
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> Option<&'a str> {
        candidates
            .iter()
            .copied()
            .find(|&cand| map_has_symbol(phoneme_id_map, cand))
    }

    fn match_multi_ipa(
        rest: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Option<(usize, String)>> {
        for &(pat, candidates) in MULTI_IPA_PATTERNS {
            if rest.starts_with(pat) {
                if let Some(hit) = pick_first_present(candidates, phoneme_id_map) {
                    return Ok(Some((pat.len(), hit.to_string())));
                }
                if pat.ends_with('\u{0303}') {
                    return Err(unmapped_symbol_error(pat));
                }
            }
        }
        Ok(None)
    }

    fn is_ignored_ipa_diacritic(ch: char) -> bool {
        matches!(
            ch,
            '\u{0329}' | '\u{032F}' | '\u{0361}' | '\u{035C}' | '\u{02B0}'
        )
    }

    fn resolve_single_char(
        lang: MultilingualLanguage,
        ch: char,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Option<String>> {
        if is_clause_punct(ch) {
            let mut buf = [0_u8; 4];
            let s = ch.encode_utf8(&mut buf);
            return Ok(
                (!phoneme_id_map.is_empty() && map_has_symbol(phoneme_id_map, s))
                    .then(|| s.to_string()),
            );
        }
        let mut buf = [0_u8; 4];
        let literal: &str = ch.encode_utf8(&mut buf);
        if is_ignored_ipa_diacritic(ch) {
            return Ok(
                (!phoneme_id_map.is_empty() && map_has_symbol(phoneme_id_map, literal))
                    .then(|| literal.to_string()),
            );
        }
        let candidates: &[&str] = match (lang, ch) {
            (MultilingualLanguage::Fr, 'y') => &["\u{E01E}", "y"],
            (MultilingualLanguage::Fr, '\u{0265}') => &["\u{0265}", "\u{E01E}"],
            (MultilingualLanguage::Es, 'r') => &["\u{E01D}", "r"],
            (_, '\u{0294}') => &["\u{0294}", "t"],
            (_, '\u{029D}') => &["\u{029D}", "\u{028E}", "j"],
            (_, '\u{1D7B}') => &["\u{026A}", "i"],
            (_, '\u{0250}') => &["\u{0250}", "\u{0259}", "a"],
            (_, '\u{025D}') => &["\u{025D}", "\u{025A}", "\u{025C}"],
            (_, '\u{026B}') => &["\u{026B}", "l"],
            (_, 'g') => &["g", "\u{0261}"],
            (_, '\u{0261}') => &["\u{0261}", "g"],
            _ => std::slice::from_ref(&literal),
        };
        pick_first_present(candidates, phoneme_id_map)
            .map(|hit| Some(hit.to_string()))
            .ok_or_else(|| unmapped_symbol_error(literal))
    }

    fn split_edge_punct(word: &str) -> (&str, &str, &str) {
        let lead_bytes = word
            .chars()
            .take_while(|&c| is_clause_punct(c) && c != '\u{02C8}' && c != '\u{02CC}')
            .map(char::len_utf8)
            .sum();
        let after_lead = word.get(lead_bytes..).unwrap_or("");
        let trail_bytes: usize = after_lead
            .chars()
            .rev()
            .take_while(|&c| is_clause_punct(c) && c != '\u{02C8}' && c != '\u{02CC}')
            .map(char::len_utf8)
            .sum();
        let core_end = after_lead.len().saturating_sub(trail_bytes);
        let lead = word.get(..lead_bytes).unwrap_or("");
        let core = after_lead.get(..core_end).unwrap_or("");
        let trail = after_lead.get(core_end..).unwrap_or("");
        (lead, core, trail)
    }

    fn push_punct_str(
        out: &mut Vec<TokenProsody>,
        punct: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) {
        if phoneme_id_map.is_empty() {
            return;
        }
        for ch in punct.chars() {
            let mut buf = [0_u8; 4];
            let s = ch.encode_utf8(&mut buf);
            if map_has_symbol(phoneme_id_map, s) {
                out.push((s.to_string(), [0, 0, 0]));
            }
        }
    }

    fn tokenize_word_core(
        lang: MultilingualLanguage,
        core: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Vec<String>> {
        let mut tokens = Vec::new();
        let mut offset = 0usize;
        while let Some(rest) = core.get(offset..).filter(|s| !s.is_empty()) {
            if let Some((consumed, mapped)) = match_multi_ipa(rest, phoneme_id_map)? {
                tokens.push(mapped);
                offset += consumed;
                continue;
            }
            let Some(ch) = rest.chars().next() else {
                break;
            };
            offset += ch.len_utf8();
            if let Some(sym) = resolve_single_char(lang, ch, phoneme_id_map)? {
                tokens.push(sym);
            }
        }
        Ok(tokens)
    }

    fn push_word_with_stress_prosody(out: &mut Vec<TokenProsody>, word_tokens: Vec<String>) {
        let word_len = word_tokens.len() as i64;
        let mut next_stress = 0_i64;
        for sym in word_tokens {
            let a2 = if sym == "\u{02C8}" {
                next_stress = 2;
                2
            } else if sym == "\u{02CC}" {
                next_stress = 1;
                1
            } else {
                std::mem::replace(&mut next_stress, 0)
            };
            out.push((sym, [0, a2, word_len]));
        }
    }

    /// Converts an IPA string for `en`, `es`, `fr`, or `pt` into Piper-Plus IPA/PUA symbols and
    /// `[0, stress, word_len]` prosody triples.
    pub(crate) fn tokenize_ipa(
        lang: MultilingualLanguage,
        ipa: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Vec<TokenProsody>> {
        let mut out = Vec::new();
        let keep_space = !phoneme_id_map.is_empty() && map_has_symbol(phoneme_id_map, " ");
        for (word_idx, raw_word) in ipa.split_whitespace().enumerate() {
            if word_idx > 0 && keep_space {
                out.push((" ".to_string(), [0, 0, 0]));
            }
            let (lead, core, trail) = split_edge_punct(raw_word);
            push_punct_str(&mut out, lead, phoneme_id_map);
            if !core.is_empty() {
                let word_tokens = tokenize_word_core(lang, core, phoneme_id_map)?;
                push_word_with_stress_prosody(&mut out, word_tokens);
            }
            push_punct_str(&mut out, trail, phoneme_id_map);
        }
        Ok(out)
    }
}

#[derive(Clone)]
struct MultilingualConfig {
    primary: MultilingualLanguage,
    available: Vec<MultilingualLanguage>,
    records_prosody: bool,
}

#[derive(Default)]
pub(crate) struct Multilingual {
    active: Option<MultilingualConfig>,
}

impl Multilingual {
    pub(crate) fn load(config: &ModelConfig, records_prosody: bool) -> DengjenResult<Self> {
        if config.effective_phoneme_type() != PhonemeType::Multilingual {
            return Ok(Self::default());
        }
        let (primary, available) = config.multilingual_available_languages()?;
        Ok(Self {
            active: Some(MultilingualConfig {
                primary,
                available,
                records_prosody,
            }),
        })
    }

    pub(crate) fn phonemize(
        &self,
        text: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
        openjtalk: &Openjtalk,
        pinyin: &Pinyin,
    ) -> DengjenResult<Phonemes> {
        let Some(cfg) = &self.active else {
            return Err(DengjenError::PhonemizationError(
                "This voice's phoneme_type is `multilingual` but no multilingual configuration was loaded"
                    .to_string(),
            ));
        };
        let cleaned = strip_control_chars(text);
        let mut sentences = Vec::new();
        for part in split_multilingual_sentences(&cleaned) {
            if let Some(framed) =
                phonemize_multilingual_sentence(cfg, part, phoneme_id_map, openjtalk, pinyin)?
            {
                sentences.push(framed);
            }
        }
        if sentences.is_empty() && cleaned.chars().any(char::is_alphanumeric) {
            return Err(DengjenError::PhonemizationError(
                "Piper-Plus multilingual phonemizer produced no phonemes for the input text"
                    .to_string(),
            ));
        }
        Ok(sentences.into())
    }
}

fn phonemize_multilingual_sentence(
    cfg: &MultilingualConfig,
    sentence: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    openjtalk: &Openjtalk,
    pinyin: &Pinyin,
) -> DengjenResult<Option<String>> {
    let segments = segment_sentence(sentence, cfg.primary, &cfg.available);
    let mut all_tokens = Vec::new();
    let mut trailing_eos = "$";

    for (idx, (lang, raw_seg)) in segments.iter().enumerate() {
        let is_last = idx + 1 == segments.len();
        match lang {
            MultilingualLanguage::Ja => {
                let (seg_tokens, ja_eos) = openjtalk.phonemize_segment(raw_seg, phoneme_id_map)?;
                all_tokens.extend(seg_tokens);
                if is_last {
                    trailing_eos = ja_eos;
                }
            }
            MultilingualLanguage::Zh => {
                all_tokens.extend(phonemize_zh_segment(pinyin, raw_seg, phoneme_id_map)?);
                if is_last {
                    trailing_eos = "$";
                }
            }
            latin_lang => {
                let normalized = normalize_cjk_punctuation_for_latin(raw_seg);
                all_tokens.extend(phonemize_latin_segment(
                    *latin_lang,
                    &normalized,
                    phoneme_id_map,
                )?);
                if is_last {
                    trailing_eos = "$";
                }
            }
        }
    }
    frame_multilingual_sentence(
        &all_tokens,
        trailing_eos,
        phoneme_id_map,
        cfg.records_prosody,
    )
}

#[cfg(feature = "pinyin")]
fn phonemize_zh_segment(
    pinyin: &Pinyin,
    segment: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
) -> DengjenResult<Vec<TokenProsody>> {
    let token_sentences = pinyin.phonemize_tokens(segment)?;
    let mut units = Vec::new();
    for tokens in token_sentences {
        for token in tokens {
            match token {
                dengjen_pinyin_phonemizer::PinyinToken::Syllable {
                    initial,
                    finale,
                    tone,
                } => {
                    let digit = tone.to_digit(10).unwrap_or(5) as u8;
                    units.push(zh::ZhRawUnit::Syllable {
                        initial,
                        finale,
                        tone: digit,
                    });
                }
                dengjen_pinyin_phonemizer::PinyinToken::Passthrough(s) => {
                    units.extend(zh::passthrough_to_units(&s)?);
                }
                _ => {}
            }
        }
    }
    zh::units_to_piper_plus(&units, phoneme_id_map)
}

#[cfg(not(feature = "pinyin"))]
fn phonemize_zh_segment(
    _pinyin: &Pinyin,
    _segment: &str,
    _phoneme_id_map: &HashMap<String, Vec<i64>>,
) -> DengjenResult<Vec<TokenProsody>> {
    Err(DengjenError::PhonemizationError(
        "Chinese phonemization for phoneme_type `Multilingual` requires the `pinyin` feature"
            .to_string(),
    ))
}

fn phonemize_latin_segment(
    lang: MultilingualLanguage,
    segment: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
) -> DengjenResult<Vec<TokenProsody>> {
    let language = lang.phonemizer_language().unwrap_or("en-US");
    let phonemes = dengjen_phonemizer::text_to_phonemes(segment, language)?;
    let joined = phonemes.sentences().join(" ");
    latin::tokenize_ipa(lang, &joined, phoneme_id_map)
}

#[cfg(test)]
mod tests {
    use super::latin::tokenize_ipa;
    use super::zh::{apply_tone_sandhi, normalize_pinyin, units_to_piper_plus, ZhRawUnit};
    use super::*;
    use crate::encoding::{encode_multilingual, TokenIds};
    use crate::phonemize::split_inline_prosody;

    fn sample_multilingual_vocab(use_pua_v2: bool) -> HashMap<String, Vec<i64>> {
        let mut syms = vec![
            "_", "^", "$", "?", "\u{E016}", "\u{E017}", "\u{E018}", "#", "[", "]", "a", "b", "d",
            "e", "f", "h", "i", "j", "k", "l", "m", "n", "o", "p", "r", "s", "t", "u", "v", "w",
            "x", "y", "z", "\u{0261}", "\u{0259}", "\u{025A}", "\u{025B}", "\u{025C}", "\u{0254}",
            "\u{0251}", "\u{00E6}", "\u{026A}", "\u{028A}", "\u{028C}", "\u{0279}", "\u{027E}",
            "\u{0283}", "\u{0292}", "\u{00F0}", "\u{03B8}", "\u{014B}", "\u{0272}", "\u{028E}",
            "\u{03B2}", "\u{0263}", "\u{0281}", "\u{00F8}", "\u{0153}", "\u{0250}", "\u{1EBD}",
            "\u{0129}", "\u{00F5}", "\u{0169}", "\u{02C8}", "\u{02CC}", "\u{02D0}", "\u{0255}",
            "\u{0264}", "\u{0268}", "\u{027B}", "\u{0282}", "\u{E00E}", "\u{E00F}", "\u{E01A}",
            "\u{E01D}", "\u{E01E}", "\u{E020}", "\u{E021}", "\u{E022}", "\u{E023}", "\u{E024}",
            "\u{E025}", "\u{E026}", "\u{E027}", "\u{E028}", "\u{E029}", "\u{E02A}", "\u{E02B}",
            "\u{E02C}", "\u{E02D}", "\u{E02E}", "\u{E02F}", "\u{E030}", "\u{E031}", "\u{E032}",
            "\u{E033}", "\u{E034}", "\u{E035}", "\u{E036}", "\u{E037}", "\u{E038}", "\u{E039}",
            "\u{E03A}", "\u{E03B}", "\u{E03C}", "\u{E03D}", "\u{E03E}", "\u{E03F}", "\u{E040}",
            "\u{E042}", "\u{E043}", "\u{E044}", "\u{E045}", "\u{E046}", "\u{E047}", "\u{E048}",
            "\u{E049}", "\u{E04A}", "\u{E054}", "\u{E055}", "\u{E056}", "\u{E057}", "\u{E058}",
        ];
        if use_pua_v2 {
            syms.extend(["\u{E062}", "\u{E063}", "\u{E064}"]);
        } else {
            syms.extend(["\u{0254}\u{026A}", "\u{0153}\u{0303}", "\u{0250}\u{0303}"]);
        }
        syms.into_iter()
            .enumerate()
            .map(|(idx, s)| (s.to_string(), vec![idx as i64]))
            .collect()
    }

    #[test]
    fn sentence_splitter_preserves_decimals_initials_and_japanese_question_clusters() {
        assert_eq!(
            split_multilingual_sentences("Pi is 3.14. Next sentence!"),
            vec!["Pi is 3.14.", "Next sentence!"]
        );
        assert_eq!(
            split_multilingual_sentences(
                "Ask Dr. Smith today. Meet J. R. R. Tolkien at St. Louis!"
            ),
            vec![
                "Ask Dr. Smith today.",
                "Meet J. R. R. Tolkien at St. Louis!"
            ]
        );
        assert_eq!(
            split_multilingual_sentences(
                "John F. Kennedy, V. I. Lenin, I. M. Pei, J.R.R. Tolkien, and M. Dupont spoke."
            ),
            vec!["John F. Kennedy, V. I. Lenin, I. M. Pei, J.R.R. Tolkien, and M. Dupont spoke."]
        );
        assert_eq!(
            split_multilingual_sentences("Pick Plan B. Then we leave."),
            vec!["Pick Plan B.", "Then we leave."]
        );
        assert_eq!(
            split_multilingual_sentences("Vitamin C. Next"),
            vec!["Vitamin C.", "Next"]
        );
        assert_eq!(
            split_multilingual_sentences("Pick Plan B. Smith agreed. Answer is C. I agree."),
            vec!["Pick Plan B.", "Smith agreed.", "Answer is C.", "I agree."]
        );
        assert_eq!(
            split_multilingual_sentences(
                "Bring fruit, e.g. apples, on Jan. 5 at No. 10. Next sentence."
            ),
            vec![
                "Bring fruit, e.g. apples, on Jan. 5 at No. 10.",
                "Next sentence."
            ]
        );
        assert_eq!(
            split_multilingual_sentences(
                "I said no. I love art. Neither did I. Mary laughed. Then we left."
            ),
            vec![
                "I said no.",
                "I love art.",
                "Neither did I.",
                "Mary laughed.",
                "Then we left."
            ]
        );
        assert_eq!(
            split_multilingual_sentences(
                "Sen. Warren and Capt. Kirk spoke. Do one more rep. Then rest."
            ),
            vec![
                "Sen. Warren and Capt. Kirk spoke.",
                "Do one more rep.",
                "Then rest."
            ]
        );
        assert_eq!(
            split_multilingual_sentences("円周率は３．１４です．次は－．５円です．"),
            vec!["円周率は３．１４です．", "次は－．５円です．"]
        );
        assert_eq!(
            split_multilingual_sentences("こんにちは！元気ですか？！"),
            vec!["こんにちは！", "元気ですか？！"]
        );
    }

    #[test]
    fn cjk_punctuation_normalizer_rewrites_fullwidth_marks_for_latin_segments() {
        assert_eq!(
            normalize_cjk_punctuation_for_latin("Hello，world。ＡＢＣ！"),
            "Hello,world.ABC!"
        );
    }

    #[test]
    fn unicode_segmenter_respects_primary_language_for_latin_and_kanji_only_ja() {
        let all = MultilingualLanguage::ALL;
        // Kanji-only text on a `Ja` voice stays Japanese rather than routing to Mandarin.
        assert_eq!(
            segment_sentence("東京", MultilingualLanguage::Ja, &all),
            vec![(MultilingualLanguage::Ja, "東京".to_string())]
        );
        // Kanji-only text without kana on a `Zh` or `En` voice routes to Mandarin.
        assert_eq!(
            segment_sentence("你好世界", MultilingualLanguage::En, &all),
            vec![(MultilingualLanguage::Zh, "你好世界".to_string())]
        );
        // Mixed Japanese + English splits cleanly while keeping Latin on the configured Latin language.
        assert_eq!(
            segment_sentence("今日はgood morningですね", MultilingualLanguage::Ja, &all),
            vec![
                (MultilingualLanguage::Ja, "今日は".to_string()),
                (MultilingualLanguage::En, "good morning".to_string()),
                (MultilingualLanguage::Ja, "ですね".to_string()),
            ]
        );
        assert_eq!(
            segment_sentence("¡Hola, mundo!", MultilingualLanguage::Es, &all),
            vec![(MultilingualLanguage::Es, "¡Hola, mundo!".to_string())]
        );
        // Middle dot U+30FB (`・`) and U+30A0 (`゠`) do not misclassify Chinese text as Japanese.
        assert_eq!(
            segment_sentence("卡尔・马克思", MultilingualLanguage::En, &all),
            vec![(MultilingualLanguage::Zh, "卡尔・马克思".to_string())]
        );
        // Standalone numbers/currencies immediately preceding CJK counters route with the CJK segment,
        // while alphanumeric model names like `MP3` keep their trailing digits with Latin.
        assert_eq!(
            segment_sentence("OK、100円です", MultilingualLanguage::Ja, &all),
            vec![
                (MultilingualLanguage::En, "OK、".to_string()),
                (MultilingualLanguage::Ja, "100円です".to_string()),
            ]
        );
        assert_eq!(
            segment_sentence("MP3は便利です", MultilingualLanguage::Ja, &all),
            vec![
                (MultilingualLanguage::En, "MP3".to_string()),
                (MultilingualLanguage::Ja, "は便利です".to_string()),
            ]
        );
    }

    #[test]
    fn chinese_pinyin_normalization_sandhi_and_pua_conversion_match_piper_plus() {
        assert_eq!(normalize_pinyin("yi"), "i");
        assert_eq!(normalize_pinyin("ya"), "ia");
        assert_eq!(normalize_pinyin("wu"), "u");
        assert_eq!(normalize_pinyin("wa"), "ua");
        assert_eq!(normalize_pinyin("yu"), "\u{00FC}");
        assert_eq!(normalize_pinyin("yuan"), "\u{00FC}an");
        assert_eq!(normalize_pinyin("lv"), "l\u{00FC}");

        let mut sandhi = vec![
            ("ni".to_string(), 3),
            ("hao".to_string(), 3),
            ("i".to_string(), 1),
            ("er".to_string(), 4),
            ("bu".to_string(), 4),
            ("shi".to_string(), 4),
        ];
        apply_tone_sandhi(&mut sandhi);
        let tones: Vec<u8> = sandhi.into_iter().map(|(_, t)| t).collect();
        assert_eq!(tones, vec![2, 3, 2, 4, 2, 4]);
        assert_eq!(
            zh::passthrough_to_units("，。").unwrap(),
            vec![ZhRawUnit::Punct('，'), ZhRawUnit::Punct('。')]
        );
        assert!(matches!(
            zh::passthrough_to_units("ㄋㄧ3"),
            Err(DengjenError::PhonemizationError(msg)) if msg.contains("ㄋㄧ3")
        ));

        let vocab = sample_multilingual_vocab(true);
        // 你好。我是学生？ + 翁 (`weng1` exercises the `uəŋ` -> `u` + `əŋ` 173-symbol fallback)
        let units = vec![
            ZhRawUnit::Syllable {
                initial: "n".into(),
                finale: "i".into(),
                tone: 3,
            },
            ZhRawUnit::Syllable {
                initial: "h".into(),
                finale: "ao".into(),
                tone: 3,
            },
            ZhRawUnit::Punct('？'),
            ZhRawUnit::Syllable {
                initial: "sh".into(),
                finale: "i".into(),
                tone: 4,
            },
            ZhRawUnit::Syllable {
                initial: "x".into(),
                finale: "ue".into(),
                tone: 2,
            },
            ZhRawUnit::Syllable {
                initial: "w".into(),
                finale: "eng".into(),
                tone: 1,
            },
        ];
        let converted = units_to_piper_plus(&units, &vocab).unwrap();
        let syms: Vec<&str> = converted.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(
            syms,
            vec![
                "n", "i", "\u{E047}", // tone2 (after T3+T3 sandhi)
                "x", "\u{E02A}", // aʊ
                "\u{E048}", // tone3
                "?", "\u{0282}", // ʂ
                "\u{E045}", // ɻ̩
                "\u{E049}", // tone4
                "\u{0255}", // ɕ
                "\u{E042}", // yɛ
                "\u{E047}", // tone2
                "u", "\u{E02F}", // əŋ fallback for uəŋ
                "\u{E046}", // tone1
            ]
        );
        assert_eq!(converted[0].1, [2, 1, 2]);
        assert_eq!(converted[3].1, [3, 2, 2]);
        assert_eq!(converted[6].1, [0, 0, 0]);
        assert_eq!(converted[7].1, [4, 1, 3]);
    }

    #[test]
    fn latin_ipa_tokenizer_maps_en_es_fr_pt_across_pua_v2_and_raw_alias_vocabs() {
        let pua_v2_vocab = sample_multilingual_vocab(true);
        let raw_alias_vocab = sample_multilingual_vocab(false);

        // English: diphthongs (`oʊ`, `ɔɪ`), affricate (`dʒ`), reduced `ᵻ` -> `ɪ`
        let en_v2 = tokenize_ipa(
            MultilingualLanguage::En,
            "həlˈoʊ bˈɔɪ dʒˈʌdʒᵻz.",
            &pua_v2_vocab,
        )
        .unwrap();
        let en_v1 = tokenize_ipa(
            MultilingualLanguage::En,
            "həlˈoʊ bˈɔɪ dʒˈʌdʒᵻz.",
            &raw_alias_vocab,
        )
        .unwrap();
        assert!(en_v2.iter().any(|(s, _)| s == "\u{E02B}")); // oʊ
        assert!(en_v2.iter().any(|(s, _)| s == "\u{E062}")); // ɔɪ -> PUA v2
        assert!(en_v1.iter().any(|(s, _)| s == "ɔɪ")); // ɔɪ -> raw v1 alias
        assert!(en_v2.iter().any(|(s, _)| s == "\u{E055}")); // dʒ

        // Spanish: trilled `r` -> `rr` (`\u{E01D}`), tap `ɾ` preserved, `tʃ` -> `\u{E054}`, `ʝ` -> `ʎ`
        let es = tokenize_ipa(
            MultilingualLanguage::Es,
            "pˈero seɲˈoɾ tʃˈiko kˈaʝe?",
            &pua_v2_vocab,
        )
        .unwrap();
        let es_syms: Vec<&str> = es.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(
            es_syms,
            vec![
                "p", "\u{02C8}", "e", "\u{E01D}", "o", "s", "e", "\u{0272}", "\u{02C8}", "o",
                "\u{027E}", "\u{E054}", "\u{02C8}", "i", "k", "o", "k", "\u{02C8}", "a",
                "\u{028E}", "e", "?"
            ]
        );

        // French: nasal vowels (`ɔ̃`, `œ̃`, `ɛ̃`, `ɑ̃`), close rounded `y` -> `y_vowel` (`\u{E01E}`)
        let fr_v2 = tokenize_ipa(
            MultilingualLanguage::Fr,
            "bɔ\u{0303}ʒˈuʁ œ\u{0303} vˈɛ\u{0303} blˈɑ\u{0303} lə- lˈyn",
            &pua_v2_vocab,
        )
        .unwrap();
        let fr_v1 = tokenize_ipa(MultilingualLanguage::Fr, "œ\u{0303}", &raw_alias_vocab).unwrap();
        assert!(fr_v2.iter().any(|(s, _)| s == "\u{E058}")); // ɔ̃
        assert!(fr_v2.iter().any(|(s, _)| s == "\u{E063}")); // œ̃ (PUA v2)
        assert_eq!(fr_v1[0].0, "œ\u{0303}"); // œ̃ (raw v1 alias)
        assert!(fr_v2.iter().any(|(s, _)| s == "\u{E056}")); // ɛ̃
        assert!(fr_v2.iter().any(|(s, _)| s == "\u{E057}")); // ɑ̃
        assert!(fr_v2.iter().any(|(s, _)| s == "\u{E01E}")); // y -> y_vowel

        // Portuguese: nasal diphthong `pˈɐ̃ʊ̃` -> `p`, `ˈ`, `\u{E064}` / `ɐ̃`, `ũ`
        let pt_v2 = tokenize_ipa(
            MultilingualLanguage::Pt,
            "pˈɐ\u{0303}ʊ\u{0303}",
            &pua_v2_vocab,
        )
        .unwrap();
        let pt_v1 = tokenize_ipa(
            MultilingualLanguage::Pt,
            "pˈɐ\u{0303}ʊ\u{0303}",
            &raw_alias_vocab,
        )
        .unwrap();
        assert_eq!(
            pt_v2.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            vec!["p", "\u{02C8}", "\u{E064}", "\u{0169}"]
        );
        assert_eq!(
            pt_v1.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            vec!["p", "\u{02C8}", "ɐ\u{0303}", "\u{0169}"]
        );
    }

    #[test]
    fn unmapped_nasal_vowels_error_instead_of_dropping_nasality() {
        // Vocabulary has oral vowels (`ɐ`, `a`, `ʊ`, `u`, `ɛ`, `e`, `œ`, `y`) and no nasal tokens.
        let oral_only: HashMap<String, Vec<i64>> = [
            "_", "^", "$", "p", "v", "y", "\u{02C8}", "\u{0250}", "a", "\u{028A}", "u", "\u{025B}",
            "e", "\u{0153}",
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, sym)| (sym.to_string(), vec![idx as i64]))
        .collect();

        for (lang, ipa, expected_missing) in [
            (
                MultilingualLanguage::Pt,
                "pˈɐ\u{0303}ʊ\u{0303}",
                "ɐ\u{0303}",
            ),
            (MultilingualLanguage::Pt, "pˈaʊ\u{0303}", "ʊ\u{0303}"),
            (MultilingualLanguage::Fr, "vˈɛ\u{0303}", "ɛ\u{0303}"),
            (MultilingualLanguage::Fr, "œ\u{0303}", "œ\u{0303}"),
            (MultilingualLanguage::Fr, "y\u{0303}", "\u{0303}"),
        ] {
            let err = tokenize_ipa(lang, ipa, &oral_only).err().unwrap();
            assert!(
                matches!(&err, DengjenError::PhonemizationError(msg) if msg.contains(expected_missing)),
                "expected missing `{expected_missing}` error for `{ipa}`, got {err:?}"
            );
        }
    }

    #[test]
    fn frame_multilingual_sentence_keeps_ids_and_inline_prosody_1_to_1_aligned() {
        for use_pua_v2 in [true, false] {
            let vocab = sample_multilingual_vocab(use_pua_v2);
            let tokens = tokenize_ipa(MultilingualLanguage::En, "bˈɔɪ", &vocab).unwrap();
            let framed = frame_multilingual_sentence(&tokens, "$", &vocab, true)
                .unwrap()
                .unwrap();
            let (_, prosody) = split_inline_prosody(&framed);
            let prosody = prosody.unwrap().unwrap();
            let ids = encode_multilingual(
                &vocab,
                &framed,
                TokenIds {
                    pad: 0,
                    bos: 1,
                    eos: 2,
                },
            );
            // ^ _ b _ ˈ _ ɔɪ _ $  ->  9 tokens and 9 prosody rows
            assert_eq!(ids.len(), 9);
            assert_eq!(ids.len(), prosody.len());
            assert_eq!(prosody[0], [0, 0, 0]); // ^
            assert_eq!(prosody[1], [0, 0, 0]); // _
            assert_eq!(prosody[2], [0, 0, 3]); // b
            assert_eq!(prosody[4], [0, 2, 3]); // ˈ
            assert_eq!(prosody[6], [0, 2, 3]); // ɔɪ
            assert_eq!(prosody[8], [0, 0, 0]); // $
        }
    }

    fn upstream_multilingual_test_medium_vocab() -> HashMap<String, Vec<i64>> {
        [
            "_", "^", "$", "?", "\u{E016}", "\u{E017}", "\u{E018}", "#", "[", "]", "a", "i", "u",
            "e", "o", "A", "I", "U", "E", "O", "\u{E000}", "\u{E001}", "\u{E002}", "\u{E003}",
            "\u{E004}", "N", "\u{E019}", "\u{E01A}", "\u{E01B}", "\u{E01C}", "\u{E005}", "q", "k",
            "\u{E006}", "\u{E007}", "g", "\u{E008}", "\u{E009}", "t", "\u{E00A}", "d", "\u{E00B}",
            "p", "\u{E00C}", "b", "\u{E00D}", "\u{E00E}", "\u{E00F}", "s", "\u{E010}", "z", "j",
            "\u{E011}", "f", "h", "\u{E012}", "v", "n", "\u{E013}", "m", "\u{E014}", "r",
            "\u{E015}", "w", "y", "\u{0251}", "\u{00E6}", "\u{028C}", "\u{0259}", "\u{0254}",
            "\u{025B}", "\u{025A}", "\u{025C}", "\u{026A}", "\u{028A}", "\u{02D0}", "\u{E053}",
            "l", "\u{0261}", "\u{014B}", "\u{0279}", "\u{0283}", "\u{0292}", "\u{03B8}",
            "\u{00F0}", "\u{E054}", "\u{E055}", "\u{02C8}", "\u{02CC}", " ", ",", ".", ";", ":",
            "!", "-", "'", "\u{E020}", "\u{E021}", "\u{E022}", "\u{E023}", "\u{E024}", "\u{0255}",
            "\u{E025}", "\u{E026}", "\u{0282}", "\u{027B}", "\u{E027}", "x", "\u{0264}",
            "\u{E01E}", "\u{E028}", "\u{E029}", "\u{E02A}", "\u{E02B}", "\u{E02C}", "\u{E02D}",
            "\u{E02E}", "\u{E02F}", "\u{E030}", "\u{E031}", "\u{E032}", "\u{E033}", "\u{E034}",
            "\u{E035}", "\u{E036}", "\u{E037}", "\u{E038}", "\u{E039}", "\u{E03A}", "\u{E03B}",
            "\u{E03C}", "\u{E03D}", "\u{E03E}", "\u{E03F}", "\u{E040}", "\u{E041}", "\u{E042}",
            "\u{E043}", "\u{E044}", "\u{E045}", "\u{0268}", "\u{E046}", "\u{E047}", "\u{E048}",
            "\u{E049}", "\u{E04A}", "\u{0272}", "\u{027E}", "\u{E01D}", "\u{03B2}", "\u{0263}",
            "\u{029D}", "\u{00A1}", "\u{00BF}", "\u{E056}", "\u{E057}", "\u{E058}", "\u{00F8}",
            "\u{0153}", "\u{0265}", "\u{0281}", "\u{2014}", "\u{2013}", "\u{2026}", "\u{00AB}",
            "\u{00BB}", "\u{00E3}", "\u{1EBD}", "\u{0129}", "\u{00F5}", "\u{0169}", "\u{028E}",
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, sym)| (sym.to_string(), vec![idx as i64]))
        .collect()
    }

    #[test]
    fn upstream_multilingual_test_medium_inventory_splits_oi_and_maps_glottal_stop() {
        let vocab = upstream_multilingual_test_medium_vocab();
        assert_eq!(vocab.len(), 173);

        // `multilingual-test-medium` leaves `U+E053` as a reserved gap and splits `ɔɪ` into `ɔ` + `ɪ`.
        let boy = tokenize_ipa(MultilingualLanguage::En, "bˈɔɪ", &vocab).unwrap();
        let boy_syms: Vec<&str> = boy.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(boy_syms, vec!["b", "\u{02C8}", "\u{0254}", "\u{026A}"]);
        assert!(!boy_syms.contains(&"\u{E053}"));

        // espeak-ng emits `ʔ` (`U+0294`) and syllabic `̩` (`U+0329`) for `button`, `kitten`,
        // `certain`, `mountain`, and `cotton`.
        let tokens = tokenize_ipa(
            MultilingualLanguage::En,
            "bˈʌʔn\u{0329}. kˈɪʔn\u{0329} sˈɜːʔn\u{0329} mˈaʊnʔn\u{0329} kˈɑːʔn\u{0329}",
            &vocab,
        )
        .unwrap();
        let syms: Vec<&str> = tokens.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(&syms[..6], &["b", "\u{02C8}", "\u{028C}", "t", "n", "."]);
        for sym in &syms {
            assert!(
                vocab.contains_key(*sym),
                "symbol `{sym}` missing from multilingual-test-medium inventory"
            );
        }
    }
}
