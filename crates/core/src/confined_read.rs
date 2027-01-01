//! Confined reads of files named in voice configs (RULE-089, SEC-005): race-free on Unix.

use crate::confined_folder::ConfinedFolder;
use crate::confined_path::PathEscapesBase;
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::path::PathBuf;

/// Why [`read_within`] returned no bytes.
#[derive(Debug)]
#[non_exhaustive]
pub enum ConfinedReadError {
    /// The path, or a symlink on the way to the file, leads outside the base directory.
    Escapes(PathEscapesBase),
    /// The file could not be opened, inspected or read, or is not a regular file.
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for ConfinedReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Escapes(escape) => escape.fmt(f),
            Self::Io { path, source } => write!(f, "cannot read `{}`: {source}", path.display()),
        }
    }
}

impl std::error::Error for ConfinedReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Escapes(escape) => Some(escape),
            Self::Io { source, .. } => Some(source),
        }
    }
}

/// Reads the whole regular file at `relative` inside `base_dir`. An empty `base_dir` is the
/// current directory.
///
/// `relative` must pass the lexical checks of [`crate::resolve_within`]. Symlinks inside
/// `base_dir` are followed while their targets stay inside it. On Unix the file is opened one
/// path component at a time without letting the kernel follow a symlink, so a symlink swapped
/// at any moment never yields bytes from outside `base_dir`. Elsewhere the opened file is
/// compared with the file at the canonical path, which leaves a narrow window open. `base_dir`
/// itself is trusted: use [`ConfinedFolder`] when someone else can replace it.
pub fn read_within(base_dir: &Path, relative: &str) -> Result<Vec<u8>, ConfinedReadError> {
    read_prefix_within(base_dir, relative, u64::MAX)
}

/// [`read_within`], but returns no more than the first `limit` bytes of the file.
pub fn read_prefix_within(
    base_dir: &Path,
    relative: &str,
    limit: u64,
) -> Result<Vec<u8>, ConfinedReadError> {
    ConfinedFolder::new(base_dir).read_prefix(relative, limit)
}

pub(crate) fn read_at_most(file: File, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}
