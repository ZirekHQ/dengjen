//! Where installed voices live: `<voices dir>/<model type>/<key>/` (RULE-083, RULE-084).

use std::path::{Path, PathBuf};

/// The environment variable that overrides the voices directory.
pub const VOICES_DIR_ENV: &str = "DENGJEN_VOICES_DIR";
/// The model type directory Piper voices install into.
pub const PIPER_MODEL_TYPE: &str = "piper";
/// The signed list of Piper voices. Its signature is at the same address plus `.minisig`.
pub const PIPER_CATALOGUE_URL: &str =
    "https://github.com/ZirekHQ/dengjen-voices-catalogue/releases/latest/download/voices.json";
/// The base URL the Piper list's file paths resolve against. Each path starts with the
/// `piper-voices` revision it was checked at.
pub const PIPER_FILES_BASE_URL: &str = "https://huggingface.co/rhasspy/piper-voices/resolve";

/// Picks `explicit`, else `env`, else `dengjen/voices` under the platform `data_dir`.
pub fn resolve_voices_dir(
    explicit: Option<PathBuf>,
    env: Option<PathBuf>,
    data_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    explicit
        .or(env)
        .or_else(|| data_dir.map(|dir| dir.join("dengjen").join("voices")))
}

pub(crate) fn model_type_dir(voices_dir: &Path, model_type: &str) -> PathBuf {
    voices_dir.join(model_type)
}

pub(crate) fn voice_dir(voices_dir: &Path, model_type: &str, key: &str) -> PathBuf {
    model_type_dir(voices_dir, model_type).join(key)
}

fn voice_file(voices_dir: &Path, model_type: &str, key: &str, extension: &str) -> PathBuf {
    voice_dir(voices_dir, model_type, key).join(format!("{key}.{extension}"))
}

/// The path of the voice's `<key>.onnx.json`.
pub fn config_path(voices_dir: &Path, model_type: &str, key: &str) -> PathBuf {
    voice_file(voices_dir, model_type, key, "onnx.json")
}

/// The path of the voice's `<key>.onnx`.
pub fn model_path(voices_dir: &Path, model_type: &str, key: &str) -> PathBuf {
    voice_file(voices_dir, model_type, key, "onnx")
}

/// The config path, only when both the config and the model are files.
pub fn installed_config_path(voices_dir: &Path, model_type: &str, key: &str) -> Option<PathBuf> {
    let config = config_path(voices_dir, model_type, key);
    (config.is_file() && model_path(voices_dir, model_type, key).is_file()).then_some(config)
}

/// Whether `query` (`ku`, `ku_TR` or `ku-tr`) names the language `code` or its language part.
pub fn language_matches(code: &str, query: &str) -> bool {
    let query = query.replace('-', "_").to_lowercase();
    let code = code.to_lowercase();
    code == query || code.starts_with(&format!("{query}_"))
}
