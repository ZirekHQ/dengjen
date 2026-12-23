//! Opening a file beneath a base directory (SEC-005). On Unix no symlink, swapped at any moment,
//! leads the open outside it; elsewhere a narrow window remains. `Ok(None)` means the path
//! leaves the base directory.

#[cfg(unix)]
pub(crate) use unix::open_beneath;

#[cfg(not(unix))]
pub(crate) use portable::open_beneath;

#[cfg(unix)]
mod unix {
    use crate::confined_path::MAX_LINK_HOPS;
    use rustix::fs::{openat, readlinkat, Mode, OFlags, CWD};
    use rustix::io::Errno;
    use std::collections::VecDeque;
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStringExt;
    use std::path::{Component, Path, PathBuf};

    const PARENT: &str = "..";

    /// Walks `relative` one component at a time from an open handle on `base_dir`, never letting
    /// the kernel follow a symlink. A symlink is read and followed only while its target stays
    /// beneath `base_dir`; an absolute target counts as beneath when it starts with `base_dir`,
    /// as given or canonical. The opened file must be a regular file.
    pub(crate) fn open_beneath(base_dir: &Path, relative: &str) -> io::Result<Option<File>> {
        let base_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let base = openat(CWD, base_dir, base_flags, Mode::empty())?;
        let mut walk = Walk {
            anchors: [
                std::fs::canonicalize(base_dir)?,
                std::path::absolute(base_dir)?,
            ],
            base,
            dirs: Vec::new(),
            pending: VecDeque::new(),
            hops: MAX_LINK_HOPS,
        };
        walk.push_front(Path::new(relative));
        walk.run()
    }

    struct Walk {
        anchors: [PathBuf; 2],
        base: OwnedFd,
        dirs: Vec<OwnedFd>,
        pending: VecDeque<OsString>,
        hops: u8,
    }

    enum Step {
        Continue,
        Escapes,
        Opened(OwnedFd),
    }

    impl Walk {
        fn run(&mut self) -> io::Result<Option<File>> {
            while let Some(name) = self.pending.pop_front() {
                match self.step(&name)? {
                    Step::Continue => {}
                    Step::Escapes => return Ok(None),
                    Step::Opened(fd) => return regular_file(fd).map(Some),
                }
            }
            Err(io::Error::from(Errno::ISDIR))
        }

        fn step(&mut self, name: &OsStr) -> io::Result<Step> {
            if name == PARENT {
                return Ok(self.leave_directory());
            }
            let last = self.pending.is_empty();
            let flags = if last {
                file_flags()
            } else {
                directory_flags()
            };
            match openat(self.current(), name, flags, Mode::empty()) {
                Ok(fd) if last => Ok(Step::Opened(fd)),
                Ok(fd) => {
                    self.dirs.push(fd);
                    Ok(Step::Continue)
                }
                Err(error) if may_be_symlink(error) => self.follow(name, error),
                Err(error) => Err(error.into()),
            }
        }

        fn leave_directory(&mut self) -> Step {
            match self.dirs.pop() {
                Some(_) => Step::Continue,
                None => Step::Escapes,
            }
        }

        fn follow(&mut self, name: &OsStr, open_error: Errno) -> io::Result<Step> {
            let Ok(target) = readlinkat(self.current(), name, Vec::new()) else {
                return Err(open_error.into());
            };
            self.hops = self.hops.checked_sub(1).ok_or(Errno::LOOP)?;
            let target = PathBuf::from(OsString::from_vec(target.into_bytes()));
            if !target.is_absolute() {
                self.push_front(&target);
                return Ok(Step::Continue);
            }
            let Some(rest) = self.below_anchor(&target) else {
                return Ok(Step::Escapes);
            };
            self.dirs.clear();
            self.push_front(&rest);
            Ok(Step::Continue)
        }

        fn below_anchor(&self, target: &Path) -> Option<PathBuf> {
            self.anchors
                .iter()
                .find_map(|anchor| target.strip_prefix(anchor).ok())
                .map(Path::to_path_buf)
        }

        fn push_front(&mut self, path: &Path) {
            let names = path.components().filter_map(|component| match component {
                Component::Normal(name) => Some(name.to_os_string()),
                Component::ParentDir => Some(OsString::from(PARENT)),
                _ => None,
            });
            names
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .for_each(|name| self.pending.push_front(name));
        }

        fn current(&self) -> &OwnedFd {
            self.dirs.last().unwrap_or(&self.base)
        }
    }

    fn may_be_symlink(error: Errno) -> bool {
        error == Errno::LOOP || error == Errno::NOTDIR || error == Errno::MLINK
    }

    fn directory_flags() -> OFlags {
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW
    }

    fn file_flags() -> OFlags {
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK
    }

    fn regular_file(fd: OwnedFd) -> io::Result<File> {
        let file = File::from(fd);
        if file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ))
        }
    }
}

#[cfg(not(unix))]
mod portable {
    use crate::confined_path::{lexically_confined, resolve_within, ResolveWithinError};
    use same_file::Handle;
    use std::fs::{self, File};
    use std::io;
    use std::path::Path;

    /// Opens the file once, then accepts it only when the opened file is the file at the
    /// canonical path beneath the canonical base. A swap between the canonical lookup and its
    /// identity check is not ruled out on this platform.
    pub(crate) fn open_beneath(base_dir: &Path, relative: &str) -> io::Result<Option<File>> {
        let joined = match resolve_within(base_dir, relative) {
            Ok(joined) => joined,
            Err(ResolveWithinError::Unresolvable { source, .. }) => return Err(source),
            Err(ResolveWithinError::Escapes(_)) => return Ok(None),
        };
        let opened = Handle::from_file(File::open(joined)?)?;
        if !opened_file_is_inside(base_dir, relative, &opened)? {
            return Ok(None);
        }
        let file = opened.as_file().try_clone()?;
        if file.metadata()?.is_file() {
            Ok(Some(file))
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ))
        }
    }

    fn opened_file_is_inside(base_dir: &Path, relative: &str, opened: &Handle) -> io::Result<bool> {
        let base = fs::canonicalize(base_dir)?;
        let joined = lexically_confined(&base, relative).map_err(io::Error::other)?;
        let canonical = fs::canonicalize(joined)?;
        Ok(canonical.starts_with(&base) && Handle::from_path(&canonical)? == *opened)
    }
}
