//! Converts pointed Hebrew to IPA.

mod consonant;
mod glyph;
mod stress;
mod syllable;
mod vowel;

/// `text` must be in NFC without cantillation marks. Words that have a sound are joined by one
/// space.
pub(crate) fn to_ipa(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(word_to_ipa)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

fn word_to_ipa(word: &str) -> String {
    let syllables = syllable::syllables(&glyph::glyphs(word));
    stress::drop_unheard_glottal_stops(&stress::stress(&syllables))
}
