//! Offsets between the text buffer, the sentence splitter and the reading.

use dengjen_app::{sentence_at, Sentence};

/// Characters before byte `byte` of `text`, the offset GTK text iterators count in.
/// 0 when `byte` is past the end or inside a character.
pub fn char_offset(text: &str, byte: usize) -> usize {
    text.get(..byte).map_or(0, |head| head.chars().count())
}

/// The sentence to start from with the caret `caret` characters into `text`: the one holding
/// the caret, or the first when the caret is past the last sentence.
pub fn start_index(text: &str, sentences: &[Sentence], caret: usize) -> usize {
    let utf16 = text.chars().take(caret).map(char::len_utf16).sum();
    sentence_at(sentences, utf16).unwrap_or(0)
}

/// The sentences of `found` that lie inside `text`, in order, beside their texts. A sentence
/// is left out when its byte span runs past `text` or does not start and end on character
/// boundaries.
pub fn readable(text: &str, found: Vec<Sentence>) -> (Vec<Sentence>, Vec<String>) {
    found
        .into_iter()
        .filter_map(|sentence| {
            let spoken = sentence.text(text)?.to_owned();
            Some((sentence, spoken))
        })
        .unzip()
}

/// The sentence `delta` sentences from `current` (the first when `None`), kept within the
/// `count` sentences of the reading. `None` when there are no sentences, or when a forward
/// move would pass the last one.
pub fn skip_target(current: Option<usize>, delta: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let target = current.unwrap_or(0).saturating_add_signed(delta);
    if delta > 0 && target > last {
        return None;
    }
    Some(target.min(last))
}

/// A character offset as GTK's `i32`, saturating.
pub fn gtk_offset(offset: usize) -> i32 {
    i32::try_from(offset).unwrap_or(i32::MAX)
}
