//! Shared `jpreprocess` dictionary loader and panic guard used by Japanese G2P backends.

use crate::{DengjenError, DengjenResult};
use jpreprocess::{JPreprocess, SystemDictionaryConfig};
use std::ffi::OsString;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};

/// Environment variable pointing to an unpacked `jpreprocess` NAIST-jdic directory.
pub const JAPANESE_DICT_ENV: &str = "DENGJEN_JA_DICT_DIR";
const UNUSABLE_DICTIONARY: &str = "the dictionary is corrupt or from another jpreprocess version";

/// A preprocessed word entry extracted from `jpreprocess` NJD analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NjdWord {
    pub surface: String,
    pub pron: String,
    pub mora_size: usize,
    pub chain_flag: bool,
}

/// Shared `jpreprocess` wrapper loaded from [`JAPANESE_DICT_ENV`].
pub struct JapaneseTokenizer {
    // Keeps model types UnwindSafe: lindera's boxed filters are not, while text_to_njd and
    // extract_fullcontext only read the engine so a panic leaves no torn state.
    engine: AssertUnwindSafe<JPreprocess<jpreprocess::DefaultTokenizer>>,
}

/// Converts a panic inside a `jpreprocess` tokenization call into [`DengjenError::PhonemizationError`].
pub fn catch_phonemization<T>(f: impl FnOnce() -> DengjenResult<T>) -> DengjenResult<T> {
    std::panic::catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(DengjenError::PhonemizationError(
            "the Japanese phonemizer panicked on this text".to_string(),
        ))
    })
}

/// Formats the actionable missing-dictionary message naming [`JAPANESE_DICT_ENV`].
pub fn unset_dictionary_message(subject: &str) -> String {
    format!("{subject} need a jpreprocess dictionary: set {JAPANESE_DICT_ENV} to its directory")
}

fn dictionary_error(path: &Path, cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::FailedToLoadResource(format!(
        "Failed to load the Japanese dictionary at `{}` (set by {JAPANESE_DICT_ENV}): {cause}",
        path.display()
    ))
}

fn load_engine(dir: &Path) -> Result<JPreprocess<jpreprocess::DefaultTokenizer>, String> {
    let dictionary = SystemDictionaryConfig::File(dir.to_path_buf())
        .load()
        .map_err(|e| e.to_string())?;
    let engine = JPreprocess::with_dictionaries(dictionary, None);
    let probe = engine.text_to_njd("日本").map_err(|e| e.to_string())?;
    // jpreprocess loads an unreadable word list without an error and then pronounces nothing.
    if probe
        .nodes
        .iter()
        .all(|node| node.get_pron().mora_size() == 0)
    {
        return Err(UNUSABLE_DICTIONARY.to_string());
    }
    Ok(engine)
}

impl JapaneseTokenizer {
    /// Loads the dictionary when [`JAPANESE_DICT_ENV`] is set, or returns `Ok(None)` when unset.
    pub fn from_env(subject: &str) -> DengjenResult<Option<Self>> {
        match std::env::var_os(JAPANESE_DICT_ENV) {
            None => Ok(None),
            some => Self::from_env_value(some, subject).map(Some),
        }
    }

    /// Loads the dictionary from an explicit [`JAPANESE_DICT_ENV`] value, validating readability.
    pub fn from_env_value(value: Option<OsString>, subject: &str) -> DengjenResult<Self> {
        let dir = value
            .map(PathBuf::from)
            .ok_or_else(|| DengjenError::FailedToLoadResource(unset_dictionary_message(subject)))?;
        let engine = std::panic::catch_unwind(|| load_engine(&dir))
            .unwrap_or_else(|_| Err(UNUSABLE_DICTIONARY.to_string()))
            .map_err(|cause| dictionary_error(&dir, cause))?;
        Ok(Self {
            engine: AssertUnwindSafe(engine),
        })
    }

    /// Extracts OpenJTalk fullcontext label strings for `sentence`.
    pub fn extract_fullcontext(&self, sentence: &str) -> DengjenResult<Vec<String>> {
        let labels = self
            .engine
            .extract_fullcontext(sentence)
            .map_err(|e| DengjenError::PhonemizationError(e.to_string()))?;
        Ok(labels.iter().map(ToString::to_string).collect())
    }

    /// Runs `text_to_njd` + `preprocess` and returns the analyzed words for `sentence`.
    pub fn extract_words(&self, sentence: &str) -> DengjenResult<Vec<NjdWord>> {
        let mut njd = self
            .engine
            .text_to_njd(sentence)
            .map_err(|e| DengjenError::PhonemizationError(e.to_string()))?;
        njd.preprocess();
        Ok(njd
            .nodes
            .iter()
            .map(|node| NjdWord {
                surface: node.get_string().to_string(),
                pron: node.get_pron().to_pure_string(),
                mora_size: node.get_pron().mora_size(),
                chain_flag: node.get_chain_flag().unwrap_or(false),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_guard_converts_panics_and_preserves_errors() {
        let panicked: DengjenResult<()> = catch_phonemization(|| panic!("tokenizer bug"));
        assert!(matches!(panicked, Err(DengjenError::PhonemizationError(_))));

        let erred: DengjenResult<()> =
            catch_phonemization(|| Err(DengjenError::PhonemizationError("bad".into())));
        assert!(matches!(erred, Err(DengjenError::PhonemizationError(m)) if m == "bad"));
    }

    #[test]
    fn invalid_or_unset_dictionary_values_name_the_environment_variable() {
        let unset = JapaneseTokenizer::from_env_value(None, "Japanese voices")
            .err()
            .map(|e| e.to_string());
        assert!(unset.is_some_and(|m| m.contains(JAPANESE_DICT_ENV)));

        let missing = JapaneseTokenizer::from_env_value(
            Some("/nonexistent/ja-dict".into()),
            "Japanese voices",
        )
        .err()
        .map(|e| e.to_string());
        assert!(missing
            .is_some_and(|m| m.contains(JAPANESE_DICT_ENV) && m.contains("/nonexistent/ja-dict")));
    }
}
