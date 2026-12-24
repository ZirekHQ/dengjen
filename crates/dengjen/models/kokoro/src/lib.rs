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

use dengjen_tts_core::{DengjenModel, DengjenResult};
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
/// - [`InvalidConfiguration`](dengjen_tts_core::DengjenError::InvalidConfiguration) if a voice file
///   is outside the folder of the config, also after following symlinks.
/// - [`FailedToLoadResource`](dengjen_tts_core::DengjenError::FailedToLoadResource) if the config or
///   a voice file is missing or damaged, if the config names no voice, or if ONNX Runtime or the
///   Japanese dictionary in `DENGJEN_JA_DICT_DIR` cannot be loaded.
#[tracing::instrument(
    target = "dengjen_tts_kokoro",
    skip_all,
    fields(config_path = %config_path.display()),
    err
)]
pub fn from_config_path(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let config = load_config(config_path)?;
    let folder = config::voice_folder(config_path);
    Ok(Arc::new(KokoroModel::from_voice_folder(config, folder)?))
}
