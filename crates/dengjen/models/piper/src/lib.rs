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

use dengjen_tts_core::{DengjenError, DengjenModel, DengjenResult};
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
    let config = ModelConfig::load(config_path)?;
    if config.streaming.unwrap_or_default() {
        return Ok(Arc::new(VitsStreamingModel::from_config(
            config,
            config_path,
            &config_path.with_file_name("encoder.onnx"),
            &config_path.with_file_name("decoder.onnx"),
        )?));
    }
    let onnx_path = one_shot_network_path(config_path)?;
    let model = VitsModel::from_config(config, config_path, &onnx_path)?;
    Ok(Arc::new(model))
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
