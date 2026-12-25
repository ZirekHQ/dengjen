//! Where installed Piper voices live and which of them are complete.

use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use dengjen_voices::{resolve_voices_dir, PIPER_MODEL_TYPE, VOICES_DIR_ENV};

/// The voice the "no voice installed" banner tells the user to install.
pub const SUGGESTED_VOICE: &str = "ku_TR-berfin_renas-medium";

/// The key prefix of Kurmanji voices, which the voice list shows first.
pub const KURMANJI_PREFIX: &str = "ku_";

/// The voices directory for an explicit override and the user data directory, the same
/// choice `dengjen voices install` makes.
pub fn resolve(env: Option<PathBuf>, data_dir: Option<PathBuf>) -> Option<PathBuf> {
    resolve_voices_dir(None, env, data_dir)
}

/// The voices directory from the environment and the user data directory.
pub fn voices_dir() -> Option<PathBuf> {
    resolve(
        std::env::var_os(VOICES_DIR_ENV).map(PathBuf::from),
        dirs::data_dir(),
    )
}

/// The config file of Piper voice `key` under `voices_dir`.
pub fn config_path(voices_dir: &Path, key: &str) -> PathBuf {
    dengjen_voices::config_path(voices_dir, PIPER_MODEL_TYPE, key)
}

/// Error for a voices directory whose Piper folder exists but cannot be listed.
#[derive(Debug)]
pub struct UnreadableVoices {
    /// The folder that could not be listed.
    pub folder: PathBuf,
    /// Why it could not be listed.
    pub error: io::Error,
}

impl fmt::Display for UnreadableVoices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let folder = self.folder.display();
        write!(f, "Cannot read the voices folder {folder}: {}", self.error)
    }
}

impl std::error::Error for UnreadableVoices {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Keys of the Piper voices under `voices_dir` that have a config file, Kurmanji voices
/// (keys starting with [`KURMANJI_PREFIX`]) first, each group in byte order. A missing Piper folder holds no voices; any other
/// failure to open it is an error. Entries that cannot be read are reported on stderr and
/// skipped.
pub fn list_voices(voices_dir: &Path) -> Result<Vec<String>, UnreadableVoices> {
    let folder = voices_dir.join(PIPER_MODEL_TYPE);
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(UnreadableVoices { folder, error }),
    };
    let mut keys: Vec<String> = entries
        .filter_map(|entry| {
            entry
                .inspect_err(|error| {
                    // Unlike `eprintln!`, a failed stderr write does not panic.
                    let _ = writeln!(
                        io::stderr(),
                        "skipping an entry of {}: {error}",
                        folder.display()
                    );
                })
                .ok()
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|key| config_path(voices_dir, key).is_file())
        .collect();
    keys.sort_by_cached_key(|key| (!key.starts_with(KURMANJI_PREFIX), key.clone()));
    Ok(keys)
}

/// The voices [`list_voices`] lists, or none when the Piper folder cannot be listed.
pub fn installed_voices(voices_dir: &Path) -> Vec<String> {
    list_voices(voices_dir).unwrap_or_default()
}

/// The installed voices, or none when there is no voices directory.
pub fn installed_voices_in(voices_dir: Option<&Path>) -> Vec<String> {
    voices_dir.map(installed_voices).unwrap_or_default()
}

/// The voices [`list_voices`] lists in `voices_dir`, with its error unchanged, or no voices
/// when there is no voices directory.
pub fn list_voices_in(voices_dir: Option<&Path>) -> Result<Vec<String>, UnreadableVoices> {
    voices_dir.map_or_else(|| Ok(Vec::new()), list_voices)
}

/// The banner for a voice listing: `None` when a voice is installed, the install command
/// when none is, and the error message when the Piper folder cannot be listed.
pub fn voices_banner(listed: &Result<Vec<String>, UnreadableVoices>) -> Option<String> {
    match listed {
        Ok(keys) if !keys.is_empty() => None,
        Ok(_) => Some(format!(
            "No voice is installed. Install one with: dengjen voices install {SUGGESTED_VOICE}"
        )),
        Err(error) => Some(error.to_string()),
    }
}
