//! Mandarin text to pinyin phonemes.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod dictionary;
mod g2pw;
mod numbers;
mod sentence;
mod syllable;
mod tokenize;

pub use numbers::normalize_numbers;
pub use syllable::PinyinToken;

use dengjen_tts_core::{ConfinedFolder, DengjenResult, Phonemes};
use dictionary::Dictionary;
use g2pw::G2pw;
use std::path::Path;
use syllable::Syllables;

/// The dictionaries and the reading model of one pinyin voice.
pub struct PinyinEngine {
    dictionary: Dictionary,
    model: G2pw,
    syllables: Syllables,
}

/// Loads an engine from a directory of dictionary, tokenizer and model files.
pub fn create_pinyin_engine(model_dir: &Path) -> DengjenResult<PinyinEngine> {
    create_pinyin_engine_in(&ConfinedFolder::new(model_dir))
}

/// [`create_pinyin_engine`] for a directory that someone else can replace: every file is read
/// through `model_dir`, which refuses links out of its folders.
pub fn create_pinyin_engine_in(model_dir: &ConfinedFolder) -> DengjenResult<PinyinEngine> {
    let dictionary = Dictionary::load(model_dir)?;
    let model = G2pw::load(model_dir, dictionary.polyphonic_readings())?;
    let syllables = Syllables::load(model_dir)?;
    Ok(PinyinEngine {
        dictionary,
        model,
        syllables,
    })
}

impl PinyinEngine {
    fn reading(&self, chars: &[char], at: usize, c: char) -> DengjenResult<Option<String>> {
        if self.model.is_polyphonic(c) {
            return self.model.read(chars, at, c).map(Some);
        }
        Ok(self.dictionary.single_reading(c))
    }

    // RULE-009, RULE-099
    fn token(&self, chars: &[char], at: usize, c: char) -> DengjenResult<Option<PinyinToken>> {
        match self.reading(chars, at, c)? {
            Some(reading) => Ok(Some(self.syllables.token(reading))),
            None => sentence::unread(c),
        }
    }

    fn sentence_tokens(&self, sentence: &str) -> DengjenResult<Vec<PinyinToken>> {
        let chars: Vec<char> = sentence.chars().collect();
        chars
            .iter()
            .enumerate()
            .filter_map(|(at, &c)| self.token(&chars, at, c).transpose())
            .collect()
    }
}

/// Returns the tokens of each sentence. An unread letter, digit or unsupported currency sign is
/// an error. Other unread symbols are left out, except pause, dash, space and end punctuation.
pub fn text_to_pinyin_tokens(
    engine: &PinyinEngine,
    text: &str,
) -> DengjenResult<Vec<Vec<PinyinToken>>> {
    sentence::split(text)
        .iter()
        .map(|sentence| engine.sentence_tokens(&normalize_numbers(sentence)))
        .collect()
}

/// Returns one phoneme string per sentence, with the same errors as [`text_to_pinyin_tokens`].
pub fn text_to_pinyin_phonemes(engine: &PinyinEngine, text: &str) -> DengjenResult<Phonemes> {
    let sentences = text_to_pinyin_tokens(engine, text)?;
    Ok(Phonemes::from(
        sentences
            .iter()
            .map(|tokens| tokens.iter().map(PinyinToken::phonemes).collect::<String>())
            .collect::<Vec<_>>(),
    ))
}
