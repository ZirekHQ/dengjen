//! Which voices are installed, and which one speaks.

use std::path::{Path, PathBuf};

use dengjen_voices::{
    config_path, is_valid_key, resolve_voices_dir, PIPER_MODEL_TYPE, VOICES_DIR_ENV,
};

use crate::settings::Settings;

/// The voices directory: `DENGJEN_VOICES_DIR`, else the one in the user's data directory.
pub fn voices_dir() -> Result<PathBuf, String> {
    let configured = std::env::var_os(VOICES_DIR_ENV).map(PathBuf::from);
    resolve_voices_dir(None, configured, dirs::data_dir())
        .ok_or_else(|| format!("cannot locate a data directory; set {VOICES_DIR_ENV}"))
}

/// The keys of the voices with a config file under `voices_dir`, sorted. A directory whose name is
/// not a valid voice key is skipped. Empty when the directory cannot be read.
pub fn installed_keys(voices_dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(voices_dir.join(PIPER_MODEL_TYPE));
    let mut keys: Vec<String> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|key| is_valid_key(key))
        .filter(|key| config_path(voices_dir, PIPER_MODEL_TYPE, key).is_file())
        .collect();
    keys.sort();
    keys
}

/// The language tag of a voice key: `ku-TR` for `ku_TR-berfin_renas-medium`.
pub fn language_of(key: &str) -> String {
    primary_part(key).replace('_', "-")
}

/// Whether `requested` names `language` or its primary subtag, ignoring case. `_` reads as `-`.
pub fn matches_language(requested: &str, language: &str) -> bool {
    let requested = requested.replace('_', "-");
    [language, primary_part(language)]
        .iter()
        .any(|tag| requested.eq_ignore_ascii_case(tag))
}

fn primary_part(tag: &str) -> &str {
    tag.split_once('-').map_or(tag, |(first, _)| first)
}

/// The named voice, else the first voice in the language, else the first voice.
pub fn pick_voice<'a>(keys: &'a [String], settings: &Settings) -> Option<&'a str> {
    let named = settings
        .synthesis_voice
        .as_ref()
        .and_then(|name| keys.iter().find(|key| *key == name));
    let in_language = settings.language.as_ref().and_then(|language| {
        keys.iter()
            .find(|key| matches_language(language, &language_of(key)))
    });
    named.or(in_language).or(keys.first()).map(String::as_str)
}
