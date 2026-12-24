//! Resource caps for the server, read from environment variables.

use crate::config::{env_lookup, non_blank, ConfigError};
use std::str::FromStr;
use tokio::sync::Semaphore;

pub const MAX_VOICES_VAR: &str = "DENGJEN_GRPC_MAX_VOICES";
pub const MAX_TEXT_BYTES_VAR: &str = "DENGJEN_GRPC_MAX_TEXT_BYTES";
pub const MAX_CONCURRENT_SYNTHESIS_VAR: &str = "DENGJEN_GRPC_MAX_CONCURRENT_SYNTHESIS";
pub const MAX_CONCURRENT_RECOGNITION_VAR: &str = "DENGJEN_GRPC_MAX_CONCURRENT_RECOGNITION";
pub const MAX_MESSAGE_BYTES_VAR: &str = "DENGJEN_GRPC_MAX_MESSAGE_BYTES";
pub const MAX_CONCURRENT_INSTALLS_VAR: &str = "DENGJEN_GRPC_MAX_CONCURRENT_INSTALLS";
pub const MAX_VOICE_BYTES_VAR: &str = "DENGJEN_GRPC_MAX_VOICE_BYTES";

/// Server-wide caps. Every value is positive, and each slot count is at most
/// [`Semaphore::MAX_PERMITS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_voices: usize,
    pub max_text_bytes: usize,
    pub max_concurrent_synthesis: usize,
    pub max_concurrent_recognition: usize,
    pub max_message_bytes: usize,
    pub max_concurrent_installs: usize,
    /// Largest voice, by the size its catalogue entry declares, that `InstallVoice` accepts.
    /// A key missing from the catalogue is not limited by this.
    pub max_voice_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_voices: 16,
            max_text_bytes: 64 * 1024,
            max_concurrent_synthesis: 4,
            max_concurrent_recognition: 1,
            max_message_bytes: 16 * 1024 * 1024,
            max_concurrent_installs: 1,
            max_voice_bytes: 1024 * 1024 * 1024,
        }
    }
}

impl Limits {
    /// Reads each cap from `lookup`. An unset or blank value keeps the default; any other value
    /// that is not a positive whole number, or a slot count above the semaphore maximum, is an
    /// error naming the variable.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let defaults = Self::default();
        Ok(Self {
            max_voices: positive(&lookup, MAX_VOICES_VAR, defaults.max_voices)?,
            max_text_bytes: positive(&lookup, MAX_TEXT_BYTES_VAR, defaults.max_text_bytes)?,
            max_concurrent_synthesis: slots(
                &lookup,
                MAX_CONCURRENT_SYNTHESIS_VAR,
                defaults.max_concurrent_synthesis,
            )?,
            max_concurrent_recognition: slots(
                &lookup,
                MAX_CONCURRENT_RECOGNITION_VAR,
                defaults.max_concurrent_recognition,
            )?,
            max_message_bytes: positive(
                &lookup,
                MAX_MESSAGE_BYTES_VAR,
                defaults.max_message_bytes,
            )?,
            max_concurrent_installs: slots(
                &lookup,
                MAX_CONCURRENT_INSTALLS_VAR,
                defaults.max_concurrent_installs,
            )?,
            max_voice_bytes: positive(&lookup, MAX_VOICE_BYTES_VAR, defaults.max_voice_bytes)?,
        })
    }

    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(env_lookup)
    }
}

fn positive<T>(
    lookup: &impl Fn(&str) -> Option<String>,
    var: &str,
    default: T,
) -> Result<T, ConfigError>
where
    T: FromStr + PartialOrd + Default,
{
    let Some(raw) = non_blank(lookup, var) else {
        return Ok(default);
    };
    raw.trim()
        .parse::<T>()
        .ok()
        .filter(|value| *value > T::default())
        .ok_or_else(|| {
            ConfigError::new(format!(
                "{var} must be a positive whole number, got `{raw}`"
            ))
        })
}

fn slots(
    lookup: &impl Fn(&str) -> Option<String>,
    var: &str,
    default: usize,
) -> Result<usize, ConfigError> {
    let count = positive(lookup, var, default)?;
    if count <= Semaphore::MAX_PERMITS {
        return Ok(count);
    }
    let raw = lookup(var).unwrap_or_default();
    Err(ConfigError::new(format!(
        "{var} must be at most {}, got `{raw}`",
        Semaphore::MAX_PERMITS
    )))
}
