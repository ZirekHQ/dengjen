//! Phoneme symbols and their token ids.

use crate::voice_files::{Confinement, VoiceFile};
use dengjen_tts_core::{DengjenError, DengjenResult};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;

const BOUNDARY_TOKEN: &str = "$";

/// The token ids of a voice, read from the `model.vocab` object of a tokenizer file.
pub struct Vocab {
    ids: HashMap<String, i64>,
    boundary_id: i64,
    max_token_chars: usize,
}

impl Vocab {
    /// Reads the tokenizer file at `vocab_path`, which must not be a symlink out of its folder.
    ///
    /// # Errors
    ///
    /// - [`DengjenError::InvalidConfiguration`] if the file is a link that leaves its folder, or its
    ///   name is not valid UTF-8.
    /// - [`DengjenError::FailedToLoadResource`] if the file cannot be read, is not valid JSON, holds
    ///   no `model.vocab` object, has an id that is not an integer, or lacks the `$` token.
    pub fn load(vocab_path: &Path) -> DengjenResult<Self> {
        Self::read(&Confinement::OwnFolder.file(vocab_path.to_path_buf()))
    }

    pub(crate) fn read(file: &VoiceFile<'_>) -> DengjenResult<Self> {
        let content = file.read("Failed to open Kokoro vocab at")?;
        let path = file.path().display();
        Self::parse(&content, &path.to_string())
    }

    fn parse(content: &[u8], path: &str) -> DengjenResult<Self> {
        let root: Value = serde_json::from_slice(content).map_err(|cause| {
            let message = format!("Failed to parse Kokoro vocab at `{path}`: {cause}");
            DengjenError::FailedToLoadResource(message).with_source(cause)
        })?;
        Self::from_json(&root, path).map_err(DengjenError::FailedToLoadResource)
    }

    fn from_json(root: &Value, path: &str) -> Result<Self, String> {
        let entries = vocab_object(root)
            .ok_or_else(|| format!("No `model.vocab` object found in `{path}`"))?;
        let ids = token_ids(entries)
            .map_err(|token| format!("Vocab entry `{token}` has a non-integer id in `{path}`"))?;
        let boundary_id = *ids
            .get(BOUNDARY_TOKEN)
            .ok_or_else(|| format!("BOS token `{BOUNDARY_TOKEN}` not found in vocab `{path}`"))?;
        let max_token_chars = ids.keys().map(|token| token.chars().count()).max();
        Ok(Self {
            ids,
            boundary_id,
            max_token_chars: max_token_chars.unwrap_or(1),
        })
    }

    /// The id that starts every token sequence.
    pub fn bos_id(&self) -> i64 {
        self.boundary_id
    }

    /// The id that ends every token sequence, which is the same as [`Self::bos_id`].
    pub fn eos_id(&self) -> i64 {
        self.boundary_id
    }

    /// The ids of the longest matching symbols, from left to right. Unknown characters are dropped.
    pub fn tokenize(&self, phonemes: &str) -> Vec<i64> {
        let mut ids = Vec::with_capacity(phonemes.len());
        let mut rest = phonemes;
        while let Some(first) = rest.chars().next() {
            let found = self.longest_match(rest);
            ids.extend(found.map(|(id, _)| id));
            let matched_len = found.map_or(first.len_utf8(), |(_, len)| len);
            rest = rest.split_at(matched_len).1;
        }
        ids
    }

    /// The first character that [`Self::tokenize`] drops or that is the `$` symbol, not counting
    /// spaces.
    pub fn unknown_symbol(&self, phonemes: &str) -> Option<char> {
        let mut rest = phonemes;
        while let Some(first) = rest.chars().next() {
            let matched_len = match self.longest_match(rest) {
                Some((_, len)) if rest.split_at(len).0 != BOUNDARY_TOKEN => len,
                None if first == ' ' => first.len_utf8(),
                _ => return Some(first),
            };
            rest = rest.split_at(matched_len).1;
        }
        None
    }

    /// The symbols of the vocabulary, sorted, without the `$` that starts and ends a sequence.
    pub fn sound_set(&self) -> Vec<String> {
        let mut symbols: Vec<String> = self
            .ids
            .keys()
            .filter(|token| !token.is_empty() && self.unknown_symbol(token).is_none())
            .cloned()
            .collect();
        symbols.sort_unstable();
        symbols
    }

    /// The id and the byte length of the longest symbol at the start of `text`.
    fn longest_match(&self, text: &str) -> Option<(i64, usize)> {
        let longest = text
            .char_indices()
            .nth(self.max_token_chars)
            .map_or(text.len(), |(end, _)| end);
        text.get(..longest)?
            .char_indices()
            .rev()
            .map(|(start, symbol)| start + symbol.len_utf8())
            .find_map(|end| Some((*self.ids.get(text.get(..end)?)?, end)))
    }
}

fn vocab_object(root: &Value) -> Option<&Map<String, Value>> {
    root.get("model")?.get("vocab")?.as_object()
}

/// The ids by token, or the first token whose id is not an integer.
fn token_ids(entries: &Map<String, Value>) -> Result<HashMap<String, i64>, &str> {
    entries
        .iter()
        .map(|(token, id)| {
            let id = id.as_i64().ok_or(token.as_str())?;
            Ok((token.clone(), id))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab(entries: &str) -> Vocab {
        let content = format!(r#"{{"model":{{"vocab":{{{entries}}}}}}}"#);
        Vocab::parse(content.as_bytes(), "tokenizer.json").unwrap()
    }

    #[test]
    fn a_sequence_starts_and_ends_with_the_dollar_id() {
        let vocab = vocab(r#""a":1,"$":7"#);
        assert_eq!((vocab.bos_id(), vocab.eos_id()), (7, 7));
    }

    #[test]
    fn the_longest_symbol_wins() {
        let vocab = vocab(r#""$":0,"t":1,"tʃ":2,"tʃːa":3,"ː":4"#);
        assert_eq!(vocab.tokenize("ttʃtʃːtʃːa"), [1, 2, 2, 4, 3]);
    }

    #[test]
    fn unknown_characters_are_dropped() {
        let vocab = vocab(r#""$":0,"t":1,"s":3"#);
        assert_eq!(vocab.tokenize("tz音s"), [1, 3]);
        assert!(vocab.tokenize("").is_empty());
    }

    #[test]
    fn the_first_character_outside_the_vocab_is_reported_and_spaces_are_not() {
        let vocab = vocab(r#""$":0,"t":1,"tʃ":2"#);
        assert_eq!(vocab.unknown_symbol("t tʃt"), None);
        assert_eq!(vocab.unknown_symbol("t ʃz"), Some('ʃ'));
    }

    #[test]
    fn a_longer_symbol_that_starts_with_the_boundary_is_known() {
        let vocab = vocab(r#""$":0,"$a":1"#);
        assert_eq!(vocab.unknown_symbol("$a $a"), None);
        assert_eq!(vocab.unknown_symbol("$a$"), Some('$'));
        assert_eq!(vocab.sound_set(), ["$a"]);
    }

    #[test]
    fn damaged_json_keeps_the_parser_error() {
        let error = Vocab::parse(b"{", "tokenizer.json").err().unwrap();
        let source = std::error::Error::source(&error).unwrap();
        assert!(source.is::<serde_json::Error>(), "{error:?}");
    }

    #[test]
    fn load_reads_a_file_from_any_folder() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tokenizer.json");
        std::fs::write(&path, r#"{"model":{"vocab":{"$":0,"t":1}}}"#).unwrap();
        assert_eq!(Vocab::load(&path).unwrap().tokenize("t"), [1]);
    }
}
