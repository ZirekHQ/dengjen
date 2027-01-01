//! Piper and Piper-Plus VITS voices for the Dengjen speech engine.
//!
//! [`from_config_path`] loads a voice from its config file. The config decides between the one-shot
//! [`VitsModel`] and the chunked [`VitsStreamingModel`].

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod config;
mod encoding;
mod inputs;
mod model_files;
mod one_shot;
mod phonemize;
mod streaming;
pub mod synth_config;
mod voice;

pub use config::{AudioConfig, ESpeakConfig, InferenceConfig, Language, ModelConfig, PhonemeType};
pub use encoding::map_phonemes_to_ids;
pub use one_shot::VitsModel;
pub use streaming::VitsStreamingModel;
pub use synth_config::PiperSynthesisConfig;

use dengjen_tts_core::{config_path_in, ConfinedFolder, DengjenError, DengjenModel, DengjenResult};
use model_files::load_session_in;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Loads the voice described by the config file at `config_path`.
///
/// A streaming voice reads `encoder.onnx` and `decoder.onnx` from the config's folder. Any other
/// voice reads the file named like the config without its last extension
/// (`voice.onnx.json` → `voice.onnx`).
///
/// # Errors
///
/// Returns an error if the config or a network file cannot be loaded, if the network's inputs are
/// not a supported VITS signature, or if a phonemizer the voice needs is not available.
#[tracing::instrument(skip_all, fields(config_path = %config_path.display()), err)]
pub fn from_config_path(config_path: &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    let folder = ConfinedFolder::containing(config_path);
    load_networks(ModelConfig::load(config_path)?, &folder, config_path)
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
    load_networks(
        ModelConfig::parse(&config_path, config)?,
        folder,
        &config_path,
    )
}

fn load_networks(
    config: ModelConfig,
    folder: &ConfinedFolder,
    config_path: &Path,
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>> {
    if config.streaming.unwrap_or_default() {
        return Ok(Arc::new(VitsStreamingModel::from_config(config, folder)?));
    }
    let session = load_session_in(folder, &one_shot_network_path(config_path)?)?;
    Ok(Arc::new(VitsModel::from_config(config, folder, session)?))
}

fn one_shot_network_path(config_path: &Path) -> DengjenResult<PathBuf> {
    config_path
        .file_stem()
        .map(|stem| config_path.with_file_name(stem))
        .ok_or_else(|| {
            DengjenError::InvalidConfiguration(format!(
                "Invalid config filename format `{}`",
                config_path.display()
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_models_preserve_send_and_sync_auto_traits() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<VitsModel>();
        assert_send_sync::<VitsStreamingModel>();
    }

    // `dengjen-tashkeel`'s `Box<dyn InferenceEngine>` is `!UnwindSafe`; without it, every other
    // phonemizer engine (including `jpreprocess` under `japanese`) keeps the public models `UnwindSafe`.
    #[cfg(not(all(feature = "espeak", feature = "tashkeel")))]
    #[test]
    fn public_models_stay_unwind_safe_without_tashkeel_dyn_engine() {
        fn assert_unwind_safe<T: std::panic::UnwindSafe>() {}
        assert_unwind_safe::<VitsModel>();
        assert_unwind_safe::<VitsStreamingModel>();
    }
}
