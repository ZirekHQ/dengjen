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

use dengjen_tts_core::{config_path_in, ConfinedFolder, DengjenModel, DengjenResult};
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
    let folder = ConfinedFolder::containing(config_path);
    load_files(config::load_config(config_path)?, &folder)
}

/// [`from_config_path`] for the config file `config_name` in `folder`, already read into `config`.
/// The config is not opened again, and every other file of the voice is read through `folder`.
///
/// # Errors
///
/// Returns the same errors as [`from_config_path`], and rejects a `config_name` that is not a single
/// file name.
#[tracing::instrument(skip_all, fields(config_path = %folder.path().join(config_name).display()), err)]
pub fn from_config_bytes(
    folder: &ConfinedFolder,
    config_name: &str,
    config: &[u8],
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let config_path = config_path_in(folder, config_name)?;
    load_files(config::parse_config(&config_path, config)?, folder)
}

fn load_files(
    config: MeloVoiceConfig,
    folder: &ConfinedFolder,
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    Ok(Arc::new(MeloTtsModel::load(config, folder)?))
}
