//! Which backend a voice config asks for (RULE-156).

use std::fmt;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

use dengjen_tts_core::{DengjenError, DengjenModel, DengjenResult};
use serde_json::Value;

/// Voice backend selected by the `model_type` field of a voice config.
///
/// Parsing is exact and case-sensitive. A config without `model_type` is a Piper voice; any other
/// value that is not a known spelling is an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModelType {
    /// `"piper"` or `"vits"`.
    Piper,
    /// `"kokoro"`.
    Kokoro,
    /// `"melotts"`.
    MeloTts,
}

impl ModelType {
    /// Canonical config spelling of this backend.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Piper => "piper",
            Self::Kokoro => "kokoro",
            Self::MeloTts => "melotts",
        }
    }
}

impl fmt::Display for ModelType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ModelType {
    type Err = DengjenError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "piper" | "vits" => Ok(Self::Piper),
            "kokoro" => Ok(Self::Kokoro),
            "melotts" => Ok(Self::MeloTts),
            other => Err(DengjenError::InvalidConfiguration(format!(
                "Unsupported model_type `{other}`: expected one of `piper`, `vits`, `kokoro`, `melotts`"
            ))),
        }
    }
}

/// Returns the `model_type` text of the voice config at `config_path`, or `piper` when the config
/// has none. The text is not checked against [`ModelType`].
///
/// # Errors
///
/// - [`DengjenError::FailedToLoadResource`] when the file cannot be read or is not JSON.
/// - [`DengjenError::InvalidConfiguration`] when `model_type` is present but is not a string.
pub fn detect_model_type(config_path: &Path) -> DengjenResult<String> {
    model_type_of(&read_config(config_path)?)
}

fn model_type_of(config: &Value) -> DengjenResult<String> {
    match config.get("model_type") {
        None => Ok(ModelType::Piper.as_str().to_owned()),
        Some(Value::String(model_type)) => Ok(model_type.clone()),
        Some(other) => Err(DengjenError::InvalidConfiguration(format!(
            "model_type must be a string, found `{other}`"
        ))),
    }
}

fn read_config(path: &Path) -> DengjenResult<Value> {
    let raw = std::fs::read_to_string(path).map_err(|why| {
        DengjenError::FailedToLoadResource(format!(
            "Failed to read model config: `{}`. Caused by: `{why}`",
            path.display()
        ))
    })?;
    parse_config(path, raw.as_bytes())
}

fn parse_config(path: &Path, config: &[u8]) -> DengjenResult<Value> {
    serde_json::from_slice(config).map_err(|why| {
        DengjenError::FailedToLoadResource(format!(
            "Failed to parse model config from file: `{}`. Caused by: `{why}`",
            path.display()
        ))
    })
}

/// Reads and parses the `model_type` of the voice config at `config_path`.
///
/// # Errors
///
/// Returns the [`detect_model_type`] error, or [`DengjenError::InvalidConfiguration`] when the
/// value is not a [`ModelType`] spelling.
pub fn read_model_type(config_path: &Path) -> DengjenResult<ModelType> {
    detect_model_type(config_path)?.parse()
}

/// Detects the backend of the voice config at `config_path` and hands both to `load`, which builds
/// the model.
///
/// # Errors
///
/// Returns the [`read_model_type`] error without calling `load`, or whatever `load` returns.
pub fn load_voice_with<F>(
    config_path: &Path,
    load: F,
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>>
where
    F: FnOnce(ModelType, &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>>,
{
    load(read_model_type(config_path)?, config_path)
}

/// [`load_voice_with`] for a config already read into `config`. `config_path` names it in errors
/// and is not opened here.
///
/// # Errors
///
/// Returns the same errors as [`load_voice_with`].
pub fn load_voice_from_config_with<F>(
    config_path: &Path,
    config: &[u8],
    load: F,
) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>>
where
    F: FnOnce(ModelType, &Path) -> DengjenResult<Arc<dyn DengjenModel + Send + Sync>>,
{
    let model_type = model_type_of(&parse_config(config_path, config)?)?.parse()?;
    load(model_type, config_path)
}
