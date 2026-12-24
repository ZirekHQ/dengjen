//! MeloTTS voices for the dengjen speech synthesis engine.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod config;
mod model;
mod network;
mod phone_sequence;
mod phonemize;
mod synth_config;

use dengjen_tts_core::{DengjenModel, DengjenResult};
use model::MeloTtsModel;
use std::path::Path;
use std::sync::Arc;

pub use config::{AudioConfig, InferenceConfig, MeloVoiceConfig, PhonemizerConfig};
pub use synth_config::MeloSynthesisConfig;

/// Loads the voice that the config file at `config_path` describes.
///
/// Logs a warning if the voice gives no id to the start, end or blank symbol. Id 0 is used then.
///
/// # Errors
///
/// - [`InvalidConfiguration`](dengjen_tts_core::DengjenError::InvalidConfiguration) if the config
///   cannot be parsed, or if a path in it cannot be inspected or is outside the folder of the
///   config, also after following symlinks.
/// - [`FailedToLoadResource`](dengjen_tts_core::DengjenError::FailedToLoadResource) if the config
///   or the network cannot be read, or if ONNX Runtime refuses the network.
/// - [`PhonemizationError`](dengjen_tts_core::DengjenError::PhonemizationError) if the voice needs
///   the `pinyin` feature and it is disabled.
/// - The error of the pinyin phonemizer if its model folder cannot be loaded.
#[tracing::instrument(skip_all, fields(config_path = %config_path.display()), err)]
pub fn from_config_path(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let config = config::load_config(config_path)?;
    let folder = config::voice_folder(config_path);
    Ok(Arc::new(MeloTtsModel::load(config, folder)?))
}
