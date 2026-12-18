//! Restores vowels word by word. A word is text between whitespace.

use super::NakdimonEngine;
use crate::script::{is_letter, is_point, is_vowel_point, DAGESH, VAV};
use dengjen_tts_core::DengjenResult;
use std::borrow::Cow;

/// Gives model points to each word that has letters but no vowel point or shuruk. Other words
/// stay as written.
/// `text` must be in NFC. The model reads the whole text, and runs only when a word needs it.
pub(crate) fn restore<'a>(engine: &NakdimonEngine, text: &'a str) -> DengjenResult<Cow<'a, str>> {
    if !text.split_whitespace().any(needs_vowels) {
        return Ok(Cow::Borrowed(text));
    }
    let predicted = engine.diacritize(text)?;
    Ok(Cow::Owned(combine(text, &predicted)))
}

/// A word made only of points has no counterpart in `predicted`.
fn combine(written: &str, predicted: &str) -> String {
    let mut predicted = predicted.split_whitespace();
    let words: Vec<&str> = written
        .split_whitespace()
        .map(|word| {
            let restored = if word.chars().all(is_point) {
                None
            } else {
                predicted.next()
            };
            restored.filter(|_| needs_vowels(word)).unwrap_or(word)
        })
        .collect();
    words.join(" ")
}

fn needs_vowels(word: &str) -> bool {
    let shuruk = [VAV, DAGESH];
    word.chars().any(is_letter)
        && !word.chars().any(is_vowel_point)
        && !word.contains(&shuruk[..].iter().collect::<String>())
}
