//! Loads a voice with the model backend its config names.
//!
//! Each backend is a Cargo feature (`piper`, `kokoro`, `melotts`), all on by
//! default. Phonemizer and execution-provider features belong to the backend
//! crates; enable them there.

#![forbid(unsafe_code)]

#[cfg(not(any(feature = "piper", feature = "kokoro", feature = "melotts")))]
compile_error!("enable at least one of the `piper`, `kokoro` or `melotts` features");

use std::path::Path;
use std::sync::Arc;

use dengjen_tts::ModelType;
use dengjen_tts_core::{config_path_in, ConfinedFolder, DengjenError, DengjenModel, DengjenResult};

/// Loads the voice described by the config at `config_path`.
///
/// # Errors
///
/// Returns an error when the config cannot be read or parsed, when its
/// `model_type` is unknown or its backend feature is off, or when the backend
/// fails to load the voice.
pub fn load_voice(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    dengjen_tts::load_voice_with(config_path, |model_type, path| match model_type {
        #[cfg(feature = "piper")]
        ModelType::Piper => dengjen_tts_piper::from_config_path(path),
        #[cfg(feature = "kokoro")]
        ModelType::Kokoro => dengjen_tts_kokoro::from_config_path(path),
        #[cfg(feature = "melotts")]
        ModelType::MeloTts => dengjen_tts_melotts::from_config_path(path),
        other => Err(unsupported(other)),
    })
}

/// [`load_voice`] for the config file `config_name` in `folder`, which the caller already read into
/// `config`. The config is not opened again, and the voice's other files are read through `folder`.
///
/// # Errors
///
/// Returns the same errors as [`load_voice`], and rejects a `config_name` that is not a single file
/// name.
pub fn load_voice_from_config(
    folder: &ConfinedFolder,
    config_name: &str,
    config: &[u8],
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let config_path = config_path_in(folder, config_name)?;
    dengjen_tts::load_voice_from_config_with(&config_path, config, |model_type, _| {
        let load = match model_type {
            #[cfg(feature = "piper")]
            ModelType::Piper => dengjen_tts_piper::from_config_bytes,
            #[cfg(feature = "kokoro")]
            ModelType::Kokoro => dengjen_tts_kokoro::from_config_bytes,
            #[cfg(feature = "melotts")]
            ModelType::MeloTts => dengjen_tts_melotts::from_config_bytes,
            other => return Err(unsupported(other)),
        };
        load(folder, config_name, config)
    })
}

/// Loads the voice at `config_path` only if it is a Piper voice, whichever
/// other backend features the build turns on.
///
/// # Errors
///
/// Returns the same errors as [`load_voice`], and rejects every non-Piper
/// `model_type`.
#[cfg(feature = "piper")]
pub fn load_piper_voice(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    dengjen_tts::load_voice_with(config_path, |model_type, path| match model_type {
        ModelType::Piper => dengjen_tts_piper::from_config_path(path),
        other => Err(unsupported(other)),
    })
}

fn unsupported(model_type: ModelType) -> DengjenError {
    DengjenError::InvalidConfiguration(format!("unsupported model type `{model_type}`"))
}
