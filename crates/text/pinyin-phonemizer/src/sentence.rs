use crate::syllable::PinyinToken;
use dengjen_tts_core::{DengjenError, DengjenResult};

const SENTENCE_ENDS: [char; 5] = ['。', '！', '？', '!', '?'];
const QUOTES: [char; 3] = ['\u{201C}', '\u{201D}', '"'];
const KEPT_PUNCTUATION: &str = "。.？?！!—…、，,：:；; ";
/// Currency signs that have no reading; the readable ones are spelled before this point.
fn is_unsupported_currency(c: char) -> bool {
    matches!(
        c,
        '¢' | '¤'
            | '\u{058F}'
            | '\u{060B}'
            | '\u{07FE}'..='\u{07FF}'
            | '\u{09F2}'..='\u{09F3}'
            | '\u{09FB}'
            | '\u{0AF1}'
            | '\u{0BF9}'
            | '\u{0E3F}'
            | '\u{17DB}'
            | '\u{20A0}'..='\u{20C0}'
            | '\u{A838}'
            | '\u{FDFC}'
            | '\u{FE69}'
            | '￠'
            | '￡'
            | '￥'..='￦'
            | '\u{11FDD}'..='\u{11FE0}'
            | '\u{1E2FF}'
            | '\u{1ECB0}'
    )
}

// RULE-247
pub(crate) fn split(text: &str) -> Vec<String> {
    let unquoted: String = text.chars().filter(|c| !QUOTES.contains(c)).collect();
    unquoted
        .split_inclusive(SENTENCE_ENDS)
        .map(str::to_string)
        .collect()
}

/// For a character with no reading: a letter, digit or unsupported currency sign is an error.
/// Other characters return `None`, except those in `KEPT_PUNCTUATION`, which pass through.
// RULE-009, RULE-099
pub(crate) fn unread(c: char) -> DengjenResult<Option<PinyinToken>> {
    if c.is_alphanumeric() || is_unsupported_currency(c) {
        return Err(DengjenError::PhonemizationError(format!(
            "No Mandarin reading for '{c}'"
        )));
    }
    Ok(KEPT_PUNCTUATION
        .contains(c)
        .then(|| PinyinToken::Passthrough(c.to_string())))
}
