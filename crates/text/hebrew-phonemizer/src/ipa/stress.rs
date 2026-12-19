//! Word stress and glottal stop cleanup.

use super::consonant::GLOTTAL_STOP;
use super::syllable::Syllable;

const STRESS: char = 'ˈ';

/// The last syllable is stressed, except in a two-syllable word ending in a consonant.
fn stressed_index(syllables: &[Syllable]) -> usize {
    match syllables {
        [_, second] if !second.coda.is_empty() => 0,
        _ => syllables.len().saturating_sub(1),
    }
}

pub(super) fn stress(syllables: &[Syllable]) -> String {
    let stressed = stressed_index(syllables);
    let mut word = String::new();
    for (index, syllable) in syllables.iter().enumerate() {
        word.push_str(&syllable.onset);
        if index == stressed {
            word.push(STRESS);
        }
        word.push(syllable.vowel);
        word.push_str(&syllable.coda);
    }
    word
}

/// A glottal stop is heard only before a vowel.
pub(super) fn drop_unheard_glottal_stops(ipa: &str) -> String {
    let before_vowel = |rest: &str| {
        let rest = rest.strip_prefix(STRESS).unwrap_or(rest);
        rest.starts_with(['a', 'e', 'i', 'o', 'u'])
    };
    ipa.char_indices()
        .filter(|&(at, c)| {
            c != GLOTTAL_STOP || ipa.get(at + c.len_utf8()..).is_some_and(before_vowel)
        })
        .map(|(_, c)| c)
        .collect()
}
