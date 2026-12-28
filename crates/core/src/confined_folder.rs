//! A folder that every read reaches again from a trusted root (SEC-005).

use crate::confined_path::{lexically_confined, or_current_dir, PathEscapesBase};
use crate::confined_read::{read_at_most, ConfinedReadError};
use crate::open_beneath::open_beneath;
use std::path::{Path, PathBuf};

/// A trusted root and the folders that lead from it to the files of one voice.
///
/// Creating a value touches no file. Each read opens the root again and walks through every
/// folder in turn, and no folder may lead out of the one before it. A folder swapped for a link
/// out of the root therefore gives [`ConfinedReadError::Escapes`], not the bytes behind the link.
/// The root itself is trusted: links on the way to it are followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfinedFolder {
    root: PathBuf,
    folders: Vec<String>,
}

impl ConfinedFolder {
    /// The folder at `root`. An empty `root` is the current directory.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            folders: Vec::new(),
        }
    }

    /// The folder that holds `file`, as a root.
    pub fn containing(file: &Path) -> Self {
        Self::new(file.parent().unwrap_or(Path::new("")))
    }

    /// The folder at `relative` inside this one.
    ///
    /// # Errors
    ///
    /// Refuses a path that is empty, absolute or has a `..` component. Links are checked by
    /// each read.
    pub fn subfolder(&self, relative: &str) -> Result<Self, PathEscapesBase> {
        lexically_confined(&self.root, relative)?;
        let mut folder = self.clone();
        folder.folders.push(relative.to_owned());
        Ok(folder)
    }

    /// The unresolved path of this folder. Reading through it skips the checks of this type.
    pub fn path(&self) -> PathBuf {
        self.folders
            .iter()
            .fold(self.root.clone(), |path, folder| path.join(folder))
    }

    /// Reads the whole regular file at `relative` inside this folder.
    ///
    /// # Errors
    ///
    /// Fails as [`crate::read_within`] does, and when one of the folders leads out of the
    /// folder before it.
    pub fn read(&self, relative: &str) -> Result<Vec<u8>, ConfinedReadError> {
        self.read_prefix(relative, u64::MAX)
    }

    /// [`ConfinedFolder::read`], but returns no more than the first `limit` bytes of the file.
    pub fn read_prefix(&self, relative: &str, limit: u64) -> Result<Vec<u8>, ConfinedReadError> {
        let joined =
            lexically_confined(&self.path(), relative).map_err(ConfinedReadError::Escapes)?;
        let io_error = |source| ConfinedReadError::Io {
            path: joined.clone(),
            source,
        };
        let file = open_beneath(or_current_dir(&self.root), &self.folders, relative)
            .map_err(io_error)?
            .ok_or_else(|| ConfinedReadError::Escapes(PathEscapesBase::new(relative)))?;
        read_at_most(file, limit).map_err(io_error)
    }
}
