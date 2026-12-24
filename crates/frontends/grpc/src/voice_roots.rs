//! Optional confinement of `LoadVoice` to configured directories, and cheap checks on the config
//! file.

use std::path::{Path, PathBuf};

pub const VOICE_ROOTS_VAR: &str = "DENGJEN_GRPC_VOICE_ROOTS";

/// Largest voice config `LoadVoice` reads.
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Directories voice configs may be loaded from. No roots configured means any path is allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceRoots(Option<Vec<PathBuf>>);

impl VoiceRoots {
    /// Reads a platform path list from [`VOICE_ROOTS_VAR`]. Unset or blank leaves loading open;
    /// an entry that is not an existing directory is an error, so a typo cannot silently open it.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let Some(raw) = lookup(VOICE_ROOTS_VAR).filter(|value| !value.trim().is_empty()) else {
            return Ok(Self(None));
        };
        let roots = std::env::split_paths(&raw)
            .filter(|root| !root.as_os_str().is_empty())
            .map(|root| existing_directory(&root))
            .collect::<Result<Vec<_>, _>>()?;
        if roots.is_empty() {
            return Err(format!("{VOICE_ROOTS_VAR} lists no directory"));
        }
        Ok(Self(Some(roots)))
    }

    /// Reads [`VOICE_ROOTS_VAR`] from the environment. A value that is not valid Unicode is an
    /// error, never unset and never a lossy path that might name a different directory.
    pub fn from_env() -> Result<Self, String> {
        let text = std::env::var_os(VOICE_ROOTS_VAR)
            .map(|raw| {
                raw.into_string()
                    .map_err(|_| format!("{VOICE_ROOTS_VAR} is not valid Unicode"))
            })
            .transpose()?;
        Self::from_lookup(|_| text.clone())
    }

    pub fn describe(&self) -> String {
        match &self.0 {
            None => "any path".to_owned(),
            Some(roots) => roots
                .iter()
                .map(|root| root.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    fn contains(&self, canonical: &Path) -> bool {
        self.0
            .as_ref()
            .is_none_or(|roots| roots.iter().any(|root| canonical.starts_with(root)))
    }
}

fn existing_directory(root: &Path) -> Result<PathBuf, String> {
    root.canonicalize()
        .ok()
        .filter(|canonical| canonical.is_dir())
        .ok_or_else(|| {
            format!(
                "{VOICE_ROOTS_VAR} entry `{}` is not an existing directory",
                root.display()
            )
        })
}

/// Resolves `path` and checks that it is a regular file inside the roots and within the size cap.
/// The error text is for the server log only and must not reach the client.
pub fn vetted_config(path: &Path, roots: &VoiceRoots) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|source| format!("cannot resolve the path: {source}"))?;
    if !roots.contains(&canonical) {
        return Err(format!("outside the directories in {VOICE_ROOTS_VAR}"));
    }
    let metadata = std::fs::metadata(&canonical)
        .map_err(|source| format!("cannot read its metadata: {source}"))?;
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    if metadata.len() > MAX_CONFIG_BYTES {
        return Err(format!(
            "{} bytes exceeds the {MAX_CONFIG_BYTES} byte limit",
            metadata.len()
        ));
    }
    Ok(canonical)
}
