//! Flushes files and folders to the disk, so a power cut cannot leave a half-written voice in
//! place (RULE-160).

use crate::error::{io_at, VoiceResult};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

/// Writes the content of the file at `path` to the disk.
pub(crate) fn sync_file(path: &Path) -> VoiceResult<()> {
    // Windows flushes only a handle that has write access.
    OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.sync_all())
        .map_err(io_at(path))
}

#[cfg(unix)]
fn flush_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

/// Only Unix can open a folder for a flush.
#[cfg(not(unix))]
fn flush_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// Accepts a filesystem, such as some network mounts, that cannot flush a folder.
fn unless_unsupported(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) =>
        {
            Ok(())
        }
        other => other,
    }
}

/// Writes the names in the folder `dir` to the disk, where the filesystem supports that.
pub(crate) fn sync_dir(dir: &Path) -> VoiceResult<()> {
    unless_unsupported(flush_dir(dir)).map_err(io_at(dir))
}

/// Writes every file in the folder `dir`, then the folder itself, to the disk.
pub(crate) fn sync_contents(dir: &Path) -> VoiceResult<()> {
    for entry in fs::read_dir(dir).map_err(io_at(dir))? {
        sync_file(&entry.map_err(io_at(dir))?.path())?;
    }
    sync_dir(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::VoiceError;

    #[test]
    fn contents_of_a_folder_sync_and_stay_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, b"abc").unwrap();
        assert_eq!(sync_contents(dir.path()), Ok(()));
        assert_eq!(fs::read(file).unwrap(), b"abc");
    }

    #[test]
    fn a_missing_file_or_folder_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("x");
        let expected = Err(VoiceError::Io(missing.clone(), io::ErrorKind::NotFound));
        assert_eq!(sync_file(&missing), expected);
        assert_eq!(sync_contents(&missing), expected);
    }

    #[test]
    fn only_an_unsupported_flush_is_ignored() {
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::Unsupported] {
            assert!(unless_unsupported(Err(kind.into())).is_ok());
        }
        let full = unless_unsupported(Err(io::ErrorKind::StorageFull.into()));
        assert_eq!(full.unwrap_err().kind(), io::ErrorKind::StorageFull);
    }
}
