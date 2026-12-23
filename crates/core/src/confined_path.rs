//! Path confinement for files named in voice configs (RULE-089, SEC-005).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Symlink hops followed while resolving one path before it counts as a loop.
pub(crate) const MAX_LINK_HOPS: u8 = 40;

/// A relative path that would leave the directory it is joined onto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathEscapesBase {
    relative: String,
}

impl PathEscapesBase {
    pub(crate) fn new(relative: &str) -> Self {
        Self {
            relative: relative.to_owned(),
        }
    }

    /// The rejected path, exactly as supplied.
    pub fn relative(&self) -> &str {
        &self.relative
    }
}

impl fmt::Display for PathEscapesBase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` must be a relative path inside its base directory",
            self.relative
        )
    }
}

impl std::error::Error for PathEscapesBase {}

/// Why [`resolve_within`] refused a path.
#[derive(Debug)]
#[non_exhaustive]
pub enum ResolveWithinError {
    /// The path, or the target of a symlink on it, lies outside the base directory.
    Escapes(PathEscapesBase),
    /// A part of the path exists but cannot be inspected, so confinement cannot be shown.
    Unresolvable { relative: String, source: io::Error },
}

impl ResolveWithinError {
    /// The rejected path, exactly as supplied.
    pub fn relative(&self) -> &str {
        match self {
            Self::Escapes(escape) => escape.relative(),
            Self::Unresolvable { relative, .. } => relative,
        }
    }
}

impl fmt::Display for ResolveWithinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Escapes(escape) => escape.fmt(f),
            Self::Unresolvable { relative, .. } => {
                write!(
                    f,
                    "`{relative}` cannot be resolved inside its base directory"
                )
            }
        }
    }
}

impl std::error::Error for ResolveWithinError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Escapes(_) => None,
            Self::Unresolvable { source, .. } => Some(source),
        }
    }
}

/// Joins `relative` onto `base_dir`, rejecting values that would leave it.
///
/// Absolute paths, drive prefixes, `..` components and the empty string are refused as
/// [`ResolveWithinError::Escapes`]. Symlinks, dangling ones included, are followed as far as the
/// filesystem allows. A target outside `base_dir` is refused as `Escapes`; a part that exists but
/// cannot be inspected is refused as [`ResolveWithinError::Unresolvable`]. Parts that do not exist
/// yet are allowed. The returned path is the unresolved join, and the check holds only at the time
/// of the call: use [`crate::read_within`] to read a file without that race.
pub fn resolve_within(base_dir: &Path, relative: &str) -> Result<PathBuf, ResolveWithinError> {
    let joined = lexically_confined(base_dir, relative).map_err(ResolveWithinError::Escapes)?;
    match resolved_target_is_inside(base_dir, &joined) {
        Ok(true) => Ok(joined),
        Ok(false) => Err(ResolveWithinError::Escapes(PathEscapesBase::new(relative))),
        Err(source) => Err(ResolveWithinError::Unresolvable {
            relative: relative.to_owned(),
            source,
        }),
    }
}

pub(crate) fn lexically_confined(
    base_dir: &Path,
    relative: &str,
) -> Result<PathBuf, PathEscapesBase> {
    let escapes = Path::new(relative).components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });
    if escapes || relative.is_empty() {
        return Err(PathEscapesBase::new(relative));
    }
    Ok(base_dir.join(relative))
}

fn resolved_target_is_inside(base_dir: &Path, target: &Path) -> io::Result<bool> {
    let base = resolve(base_dir, MAX_LINK_HOPS)?;
    Ok(resolve(target, MAX_LINK_HOPS)?.starts_with(base))
}

/// `path`, or the current directory when `path` is empty.
pub(crate) fn or_current_dir(path: &Path) -> &Path {
    if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    }
}

/// The canonical form of `path`'s deepest existing ancestor, with the missing rest appended.
fn resolve(path: &Path, hops: u8) -> io::Result<PathBuf> {
    let path = or_current_dir(path);
    match fs::canonicalize(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => resolve_missing(path, hops),
        other => other,
    }
}

fn resolve_missing(path: &Path, hops: u8) -> io::Result<PathBuf> {
    let parent = path.parent().ok_or_else(unresolvable)?;
    let name = path.file_name().ok_or_else(unresolvable)?;
    // Without the trailing `/` or `/.` that `path` may have, which would make the lookup follow the link.
    match link_target(&parent.join(name))? {
        Some(target) => follow_dangling_link(parent, &target, hops),
        None => Ok(resolve(parent, hops)?.join(name)),
    }
}

/// The target of the link at `path`, or `None` when `path` is missing or is not a link.
/// Every other failure to inspect `path` is an error.
fn link_target(path: &Path) -> io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_symlink() => fs::read_link(path).map(Some),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn follow_dangling_link(parent: &Path, target: &Path, hops: u8) -> io::Result<PathBuf> {
    let remaining = hops.checked_sub(1).ok_or_else(unresolvable)?;
    resolve(&resolve(parent, remaining)?.join(target), remaining)
}

fn unresolvable() -> io::Error {
    io::Error::other("path cannot be resolved")
}

#[cfg(test)]
mod tests {
    use super::link_target;
    use std::fs;

    #[test]
    fn rule089_sec005_a_missing_path_and_a_regular_file_have_no_link_target() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        fs::write(&file, b"m").unwrap();
        assert_eq!(link_target(&file).unwrap(), None);
        assert_eq!(link_target(&dir.path().join("missing")).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn rule089_sec005_a_link_that_cannot_be_inspected_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        fs::write(&file, b"m").unwrap();
        let error = link_target(&file.join("past-a-file")).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotADirectory);
    }
}
