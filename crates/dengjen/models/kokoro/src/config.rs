//! The voice config file.

use dengjen_tts_core::{resolve_within, DengjenError, DengjenResult};
use serde::Deserialize;
use std::error::Error;
use std::fs::File;
use std::path::{Path, PathBuf};

const MODEL_TYPE: &str = "kokoro";

#[derive(Deserialize)]
struct RawKokoroVoiceConfig {
    model_type: String,
    model_path: String,
    voices_dir: String,
    vocab_path: String,
    sample_rate: u32,
    voices: Vec<String>,
}

/// The files and voices of one Kokoro model.
#[derive(Debug, Clone)]
pub struct KokoroVoiceConfig {
    pub model_path: PathBuf,
    pub voices_dir: PathBuf,
    pub vocab_path: PathBuf,
    pub sample_rate: u32,
    pub voices: Vec<String>,
}

/// Reads the config file at `config_path`. Its paths are relative to the folder of that file.
///
/// # Errors
///
/// - [`DengjenError::FailedToLoadResource`] if the file cannot be read or parsed, or describes
///   another model type.
/// - [`DengjenError::InvalidConfiguration`] if a path is empty or absolute, leaves the folder, or
///   cannot be inspected.
pub fn load_config(config_path: &Path) -> DengjenResult<KokoroVoiceConfig> {
    confine(read_manifest(config_path)?, config_path)
}

/// [`load_config`] for the already read contents of the config file at `config_path`.
pub(crate) fn parse_config(config_path: &Path, config: &[u8]) -> DengjenResult<KokoroVoiceConfig> {
    let manifest =
        serde_json::from_slice(config).map_err(|cause| failure("parse", config_path, cause))?;
    confine(manifest, config_path)
}

fn confine(manifest: RawKokoroVoiceConfig, config_path: &Path) -> DengjenResult<KokoroVoiceConfig> {
    if manifest.model_type != MODEL_TYPE {
        return Err(DengjenError::FailedToLoadResource(format!(
            "Expected model_type \"{MODEL_TYPE}\", got \"{}\"",
            manifest.model_type
        )));
    }
    let folder = voice_folder(config_path);
    Ok(KokoroVoiceConfig {
        model_path: resolve_within(folder, "model_path", &manifest.model_path)?,
        voices_dir: resolve_within(folder, "voices_dir", &manifest.voices_dir)?,
        vocab_path: resolve_within(folder, "vocab_path", &manifest.vocab_path)?,
        sample_rate: manifest.sample_rate,
        voices: manifest.voices,
    })
}

/// The folder that must hold every file of the voice.
pub(crate) fn voice_folder(config_path: &Path) -> &Path {
    config_path.parent().unwrap_or(Path::new("."))
}

fn read_manifest(config_path: &Path) -> DengjenResult<RawKokoroVoiceConfig> {
    let file = File::open(config_path).map_err(|cause| failure("open", config_path, cause))?;
    serde_json::from_reader(file).map_err(|cause| failure("parse", config_path, cause))
}

fn failure(
    action: &str,
    config_path: &Path,
    cause: impl Error + Send + Sync + 'static,
) -> DengjenError {
    DengjenError::FailedToLoadResource(format!(
        "Failed to {action} Kokoro config at `{}`",
        config_path.display()
    ))
    .with_source(cause)
}
