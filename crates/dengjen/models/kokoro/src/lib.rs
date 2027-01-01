//! Kokoro voices for the dengjen speech synthesis engine.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod config;
#[cfg(feature = "japanese")]
mod japanese;
mod model;
mod phonemize;
mod streaming;
mod token_pieces;
mod vocab;
mod voice_files;
mod voice_style;

use dengjen_tts_core::{config_path_in, ConfinedFolder, DengjenModel, DengjenResult};
use std::path::Path;
use std::sync::Arc;

pub use config::{load_config, KokoroVoiceConfig};
pub use model::KokoroModel;
pub use phonemize::text_to_kokoro_phonemes;
pub use vocab::Vocab;
pub use voice_style::VoiceStyles;

/// Loads the voice that the config file at `config_path` describes.
///
/// # Errors
///
/// - [`InvalidConfiguration`](dengjen_tts_core::DengjenError::InvalidConfiguration) if a path in the
///   config is empty or absolute, or if a voice file is outside the folder of the config, also after
///   following symlinks.
/// - [`FailedToLoadResource`](dengjen_tts_core::DengjenError::FailedToLoadResource) if the config or
///   a voice file is missing or damaged, if the config names another `model_type` or no voice, if the
///   network keeps its weights in a separate file or is in the ORT format, or if ONNX Runtime cannot
///   be set up. With the `japanese` feature, also if a voice id starts with `j` and
///   `DENGJEN_JA_DICT_DIR` is set to a dictionary that cannot be loaded.
#[tracing::instrument(
    target = "dengjen_tts_kokoro",
    skip_all,
    fields(config_path = %config_path.display()),
    err
)]
pub fn from_config_path(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let folder = ConfinedFolder::containing(config_path);
    load_files(load_config(config_path)?, &folder)
}

/// [`from_config_path`] for the config file `config_name` in `folder`, already read into `config`.
/// The config is not opened again, and every other file of the voice is read through `folder`.
///
/// # Errors
///
/// Returns the same errors as [`from_config_path`], and rejects a `config_name` that is not a single
/// file name.
#[tracing::instrument(
    target = "dengjen_tts_kokoro",
    skip_all,
    fields(config_path = %folder.path().join(config_name).display()),
    err
)]
pub fn from_config_bytes(
    folder: &ConfinedFolder,
    config_name: &str,
    config: &[u8],
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let config_path = config_path_in(folder, config_name)?;
    load_files(config::parse_config(&config_path, config)?, folder)
}

fn load_files(
    config: KokoroVoiceConfig,
    folder: &ConfinedFolder,
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    Ok(Arc::new(KokoroModel::from_voice_folder(config, folder)?))
}
