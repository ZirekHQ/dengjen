//! Confinement of `LoadVoice` to allowed directories, and cheap checks on the config file.

use crate::network_path::leaves_roots;
use dengjen_core::ConfinedFolder;
use std::path::{Path, PathBuf};

pub const VOICE_ROOTS_VAR: &str = "DENGJEN_GRPC_VOICE_ROOTS";

/// Largest voice config `LoadVoice` reads.
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Directories voice configs may be loaded from. The default allows any path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceRoots(Allowed);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Allowed {
    #[default]
    Any,
    Listed(Vec<PathBuf>),
    /// Resolved on each check, so an install may create the directory after startup.
    Managed(Option<PathBuf>),
}

impl VoiceRoots {
    /// Reads a platform path list from [`VOICE_ROOTS_VAR`]. Unset or blank leaves loading open;
    /// an entry that is not an existing directory is an error, so a typo cannot silently open it.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let Some(raw) = lookup(VOICE_ROOTS_VAR).filter(|value| !value.trim().is_empty()) else {
            return Ok(Self(Allowed::Any));
        };
        let roots = std::env::split_paths(&raw)
            .filter(|root| !root.as_os_str().is_empty())
            .map(|root| existing_directory(&root))
            .collect::<Result<Vec<_>, _>>()?;
        if roots.is_empty() {
            return Err(format!("{VOICE_ROOTS_VAR} lists no directory"));
        }
        Ok(Self(Allowed::Listed(roots)))
    }

    /// Confines unconfigured roots to `voices_dir`, or to nothing when there is none. Configured
    /// roots are kept.
    pub fn or_managed(self, voices_dir: Option<PathBuf>) -> Self {
        match self.0 {
            Allowed::Any => Self(Allowed::Managed(voices_dir)),
            configured => Self(configured),
        }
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
            Allowed::Any => "any path".to_owned(),
            Allowed::Listed(roots) => roots
                .iter()
                .map(|root| root.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
            Allowed::Managed(Some(dir)) => dir.display().to_string(),
            Allowed::Managed(None) => "no path".to_owned(),
        }
    }

    fn refusal(&self) -> String {
        match self.0 {
            Allowed::Managed(_) => {
                format!("outside the voices directory; set {VOICE_ROOTS_VAR} to allow other paths")
            }
            _ => format!("outside the directories in {VOICE_ROOTS_VAR}"),
        }
    }

    /// The directory the open of `canonical` must stay inside: the allowed root that holds it, or
    /// its own folder when loading is open. `None` refuses the path.
    fn base_of(&self, canonical: &Path) -> Option<PathBuf> {
        match self.canonical_roots() {
            None => canonical.parent().map(Path::to_path_buf),
            Some(roots) => roots.into_iter().find(|root| canonical.starts_with(root)),
        }
    }

    /// The allowed directories, or `None` when loading is open.
    fn canonical_roots(&self) -> Option<Vec<PathBuf>> {
        match &self.0 {
            Allowed::Any => None,
            Allowed::Listed(roots) => Some(roots.clone()),
            Allowed::Managed(dir) => {
                let existing = dir.as_ref().and_then(|dir| dir.canonicalize().ok());
                Some(existing.into_iter().collect())
            }
        }
    }

    /// Refuses a path whose text alone puts it outside the roots, without touching it.
    fn check_unresolved(&self, path: &Path) -> Result<(), String> {
        match self.canonical_roots() {
            Some(roots) if leaves_roots(path, &roots) => Err(self.refusal()),
            _ => Ok(()),
        }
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

/// A voice config that passed the checks of [`vetted_config`].
#[derive(Debug)]
pub struct VettedConfig {
    /// The canonical path of the config.
    pub path: PathBuf,
    /// The bytes that were checked. Load these, not the file at `path`.
    pub contents: Vec<u8>,
    /// The folder of the config, confined to the allowed directory. Read the voice's other files
    /// through it.
    pub folder: ConfinedFolder,
    /// The file name of the config in `folder`.
    pub name: String,
}

/// Resolves `path` and reads it once, if it is a regular file inside the roots and within the size
/// cap. On Windows, when `roots` limits loading, it refuses a path that names another machine or a
/// device before it resolves the path. The error text is for the server log only and must not reach
/// the client.
pub fn vetted_config(path: &Path, roots: &VoiceRoots) -> Result<VettedConfig, String> {
    roots.check_unresolved(path)?;
    let canonical = path
        .canonicalize()
        .map_err(|source| format!("cannot resolve the path: {source}"))?;
    let base = roots.base_of(&canonical).ok_or_else(|| roots.refusal())?;
    let metadata = std::fs::metadata(&canonical)
        .map_err(|source| format!("cannot read its metadata: {source}"))?;
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    within_cap(metadata.len())?;
    let vetted = read_once(&base, &canonical)?;
    within_cap(vetted.contents.len() as u64)?;
    Ok(vetted)
}

fn within_cap(bytes: u64) -> Result<(), String> {
    if bytes > MAX_CONFIG_BYTES {
        return Err(format!(
            "{bytes} bytes exceeds the {MAX_CONFIG_BYTES} byte limit"
        ));
    }
    Ok(())
}

/// Reads one byte past the cap at most. The open stays inside `base`, even when a directory or the
/// file below it is replaced by a symlink after the check.
fn read_once(base: &Path, canonical: &Path) -> Result<VettedConfig, String> {
    let (folder, name) = folder_and_name(base, canonical)?;
    let contents = folder
        .read_prefix(&name, MAX_CONFIG_BYTES + 1)
        .map_err(|source| format!("cannot read `{}`: {source}", canonical.display()))?;
    Ok(VettedConfig {
        path: canonical.to_path_buf(),
        contents,
        folder,
        name,
    })
}

fn folder_and_name(base: &Path, canonical: &Path) -> Result<(ConfinedFolder, String), String> {
    let below = |path: &Path| path.to_str().map(str::to_owned);
    let relative = canonical.strip_prefix(base).ok();
    let parent = relative.and_then(Path::parent).and_then(below);
    let name = relative
        .and_then(Path::file_name)
        .and_then(|name| below(Path::new(name)));
    let (Some(parent), Some(name)) = (parent, name) else {
        return Err("the path below the allowed directory is not UTF-8".to_owned());
    };
    let root = ConfinedFolder::new(base);
    if parent.is_empty() {
        return Ok((root, name));
    }
    let folder = root.subfolder(&parent).map_err(|error| error.to_string())?;
    Ok((folder, name))
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;
    use crate::test_links::link_folder;

    #[test]
    fn a_directory_swapped_for_a_link_out_of_the_base_is_not_read_through() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        std::fs::write(outside.path().join("c.json"), "outside").unwrap();
        link_folder(outside.path(), &base.join("voice"));

        let read = read_once(&base, &base.join("voice").join("c.json"));

        let error = read.unwrap_err();
        assert!(error.contains("inside its base directory"), "{error}");
    }
}
