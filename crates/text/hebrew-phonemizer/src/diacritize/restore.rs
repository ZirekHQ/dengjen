//! Restores vowels word by word. A word is text between whitespace.

use super::NakdimonEngine;
use crate::script::{is_letter, is_point, is_vowel_point, DAGESH, SHIN_DOT, SIN_DOT, VAV};
use dengjen_tts_core::DengjenResult;
use std::borrow::Cow;

/// Gives model points to each word that has letters but no vowel point or shuruk; its written
/// dagesh, shin dot and sin dot stay. Other words stay as written.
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
    let words: Vec<String> = written
        .split_whitespace()
        .map(|word| {
            let restored = if word.chars().all(is_point) {
                None
            } else {
                predicted.next()
            };
            restored
                .filter(|_| needs_vowels(word))
                .map_or_else(|| word.to_owned(), |model| keep_written_dots(word, model))
        })
        .collect();
    words.join(" ")
}

/// Puts the dagesh, shin dot and sin dot of `written` on the model's reading of the same word.
/// `predicted` must hold the same characters as `written`, apart from points.
fn keep_written_dots(written: &str, predicted: &str) -> String {
    clusters(written)
        .into_iter()
        .zip(clusters(predicted))
        .flat_map(|((_, own), (base, model))| {
            let dots: Vec<char> = own.into_iter().filter(|&c| is_dot(c)).collect();
            let rest: Vec<char> = model
                .into_iter()
                .filter(|&mark| !dots.iter().any(|&dot| same_dot(dot, mark)))
                .collect();
            std::iter::once(base).chain(dots).chain(rest)
        })
        .collect()
}

/// Each character of `word` that is not a point, with the points written after it. Points
/// before the first such character are dropped.
fn clusters(word: &str) -> Vec<(char, Vec<char>)> {
    word.chars().fold(Vec::new(), |mut found, c| {
        if !is_point(c) {
            found.push((c, Vec::new()));
        } else if let Some((_, points)) = found.last_mut() {
            points.push(c);
        }
        found
    })
}

fn is_dot(c: char) -> bool {
    matches!(c, DAGESH | SHIN_DOT | SIN_DOT)
}

/// Whether a written dot replaces the model's `predicted` mark: a shin dot and a sin dot replace
/// each other.
fn same_dot(written: char, predicted: char) -> bool {
    let is_shin_or_sin = |c| matches!(c, SHIN_DOT | SIN_DOT);
    written == predicted || (is_shin_or_sin(written) && is_shin_or_sin(predicted))
}

fn needs_vowels(word: &str) -> bool {
    let shuruk = [VAV, DAGESH];
    word.chars().any(is_letter)
        && !word.chars().any(is_vowel_point)
        && !word.contains(&shuruk[..].iter().collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::keep_written_dots;

    #[test]
    fn rule_212_a_written_shin_dot_replaces_the_model_sin_dot() {
        assert_eq!(
            keep_written_dots("\u{05E9}\u{05C1}", "\u{05E9}\u{05C2}\u{05B7}"),
            "\u{05E9}\u{05C1}\u{05B7}"
        );
    }

    #[test]
    fn rule_212_a_written_sin_dot_replaces_the_model_shin_dot() {
        assert_eq!(
            keep_written_dots("\u{05E9}\u{05C2}", "\u{05E9}\u{05C1}\u{05B7}"),
            "\u{05E9}\u{05C2}\u{05B7}"
        );
    }
}
