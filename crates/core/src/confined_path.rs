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

/// The canonical form of `path`'s deepest existing ancestor, with the missing rest appended.
fn resolve(path: &Path, hops: u8) -> io::Result<PathBuf> {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    match fs::canonicalize(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => resolve_missing(path, hops),
        other => other,
    }
}

fn resolve_missing(path: &Path, hops: u8) -> io::Result<PathBuf> {
    let parent = path.parent().ok_or_else(unresolvable)?;
    match fs::read_link(path) {
        Ok(target) => follow_dangling_link(parent, &target, hops),
        Err(_) => {
            let name = path.file_name().ok_or_else(unresolvable)?;
            Ok(resolve(parent, hops)?.join(name))
        }
    }
}

fn follow_dangling_link(parent: &Path, target: &Path, hops: u8) -> io::Result<PathBuf> {
    let remaining = hops.checked_sub(1).ok_or_else(unresolvable)?;
    resolve(&resolve(parent, remaining)?.join(target), remaining)
}

fn unresolvable() -> io::Error {
    io::Error::other("path cannot be resolved")
}
