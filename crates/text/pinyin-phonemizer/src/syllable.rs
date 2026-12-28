use dengjen_tts_core::{ConfinedFolder, DengjenError, DengjenResult};
use std::collections::HashMap;
use std::path::Path;

// Two-letter initials come first so that they win the prefix match.
const INITIALS: [&str; 23] = [
    "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x", "r",
    "z", "c", "s", "y", "w",
];

/// One unit of phonemized text.
#[non_exhaustive]
pub enum PinyinToken {
    Syllable {
        initial: String,
        finale: String,
        tone: char,
    },
    /// Punctuation, or a reading that is not a toned pinyin syllable.
    Passthrough(String),
}

impl PinyinToken {
    // RULE-011
    pub(crate) fn phonemes(&self) -> String {
        match self {
            Self::Syllable {
                initial,
                finale,
                tone,
            } => {
                let initial = if initial.is_empty() { "Ø" } else { initial };
                format!("{initial}{finale}{tone}")
            }
            Self::Passthrough(text) => text.clone(),
        }
    }
}

fn split_tone(pinyin: &str) -> Option<(&str, char)> {
    let mut chars = pinyin.chars();
    let tone = chars.next_back().filter(|t| matches!(t, '1'..='9'))?;
    let base = chars.as_str();
    let letters = !base.is_empty() && base.chars().all(|c| c.is_ascii_lowercase());
    letters.then_some((base, tone))
}

fn split_syllable(pinyin: &str) -> Option<PinyinToken> {
    let (base, tone) = split_tone(pinyin)?;
    let (initial, finale) = INITIALS
        .iter()
        .find_map(|&initial| Some((initial, base.strip_prefix(initial)?)))
        .unwrap_or(("", base));
    Some(PinyinToken::Syllable {
        initial: initial.to_string(),
        finale: finale.to_string(),
        tone,
    })
}

/// The table from toneless bopomofo to toneless pinyin.
pub(crate) struct Syllables(HashMap<String, String>);

fn load_error(path: &Path, cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::PhonemizationError(format!(
        "Failed to load pinyin phonemizer model file {}: {cause}",
        path.display()
    ))
}

impl Syllables {
    pub(crate) fn load(model_dir: &ConfinedFolder) -> DengjenResult<Self> {
        let name = "bopomofo_to_pinyin_wo_tune_dict.json";
        let path = model_dir.path().join(name);
        let raw = model_dir.read(name).map_err(|e| load_error(&path, e))?;
        serde_json::from_slice(&raw)
            .map(Self)
            .map_err(|e| load_error(&path, e))
    }

    fn pinyin(&self, bopomofo: &str) -> Option<String> {
        let mut chars = bopomofo.chars();
        let tone = chars.next_back().filter(char::is_ascii_digit)?;
        let pinyin = self.0.get(chars.as_str())?;
        Some(format!("{pinyin}{tone}"))
    }

    // RULE-009, RULE-011
    pub(crate) fn token(&self, bopomofo: String) -> PinyinToken {
        match self.pinyin(&bopomofo) {
            Some(pinyin) => split_syllable(&pinyin).unwrap_or(PinyinToken::Passthrough(pinyin)),
            None => PinyinToken::Passthrough(bopomofo),
        }
    }
}
