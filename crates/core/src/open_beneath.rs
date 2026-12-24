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
    use rustix::fs::{
        fstat, openat, readlinkat, stat, statat, AtFlags, FileType, Mode, OFlags, CWD,
    };
    use rustix::io::Errno;
    use std::collections::VecDeque;
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::{Component, Path, PathBuf};

    const PARENT: &str = "..";
    const CURRENT: &str = ".";

    /// The access a walk needs on a directory: search permission on Linux and Android,
    /// read permission elsewhere.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const DIRECTORY_ACCESS: OFlags = OFlags::PATH;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const DIRECTORY_ACCESS: OFlags = OFlags::RDONLY;

    /// Walks `relative` one component at a time from an open handle on `base_dir`, never letting
    /// the kernel follow a symlink. A symlink is read and followed only while its target stays
    /// beneath `base_dir`; an absolute target counts as beneath when one of its leading
    /// directories is `base_dir` itself, under any name. The opened file must be a regular file.
    pub(crate) fn open_beneath(base_dir: &Path, relative: &str) -> io::Result<Option<File>> {
        let base_flags = DIRECTORY_ACCESS | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let base = openat(CWD, base_dir, base_flags, Mode::empty())?;
        let mut walk = Walk {
            base,
            dirs: Vec::new(),
            pending: VecDeque::new(),
            hops: MAX_LINK_HOPS,
        };
        let relative = Path::new(relative);
        walk.push_front(relative, names_directory(relative));
        walk.run()
    }

    struct Walk {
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
            if name == CURRENT {
                return Ok(Step::Continue);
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
            let target = match readlinkat(self.current(), name, Vec::new()) {
                Ok(target) => target,
                Err(Errno::INVAL) if self.was_swapped(name, open_error) => return self.retry(name),
                Err(_) => return Err(open_error.into()),
            };
            self.use_hop()?;
            let target = PathBuf::from(OsString::from_vec(target.into_bytes()));
            let as_directory = names_directory(&target);
            if !target.is_absolute() {
                self.push_front(&target, as_directory);
                return Ok(Step::Continue);
            }
            let Some(rest) = self.below_base(&target)? else {
                return Ok(Step::Escapes);
            };
            self.dirs.clear();
            self.push_front(rest, as_directory);
            Ok(Step::Continue)
        }

        /// Whether `name` changed between the failed open and the link read, which found no symlink.
        /// A regular file in the place of a directory also fails with `NOTDIR`, without a swap.
        fn was_swapped(&self, name: &OsStr, open_error: Errno) -> bool {
            let now = || statat(self.current(), name, AtFlags::SYMLINK_NOFOLLOW);
            open_error != Errno::NOTDIR
                || now().is_ok_and(|found| {
                    let kind = FileType::from_raw_mode(found.st_mode);
                    kind == FileType::Directory || kind == FileType::Symlink
                })
        }

        /// Opens `name` again after it stopped being a symlink between the open and the link read.
        fn retry(&mut self, name: &OsStr) -> io::Result<Step> {
            self.use_hop()?;
            self.pending.push_front(name.to_os_string());
            Ok(Step::Continue)
        }

        fn use_hop(&mut self) -> io::Result<()> {
            self.hops = self.hops.checked_sub(1).ok_or(Errno::LOOP)?;
            Ok(())
        }

        fn below_base<'a>(&self, target: &'a Path) -> io::Result<Option<&'a Path>> {
            let base = fstat(&self.base)?;
            let is_base = |path: &&Path| {
                stat(*path)
                    .is_ok_and(|found| (found.st_dev, found.st_ino) == (base.st_dev, base.st_ino))
            };
            Ok(target
                .ancestors()
                .find(is_base)
                .and_then(|ancestor| target.strip_prefix(ancestor).ok()))
        }

        fn push_front(&mut self, path: &Path, as_directory: bool) {
            let names = path.components().filter_map(|component| match component {
                Component::Normal(name) => Some(name.to_os_string()),
                Component::ParentDir => Some(OsString::from(PARENT)),
                _ => None,
            });
            names
                .chain(as_directory.then(|| OsString::from(CURRENT)))
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .for_each(|name| self.pending.push_front(name));
        }

        fn current(&self) -> &OwnedFd {
            self.dirs.last().unwrap_or(&self.base)
        }
    }

    /// Whether `path` ends in `/` or `/.`, which [`Path::components`] drops.
    fn names_directory(path: &Path) -> bool {
        let bytes = path.as_os_str().as_bytes();
        bytes.ends_with(b"/") || bytes.ends_with(b"/.")
    }

    fn may_be_symlink(error: Errno) -> bool {
        error == Errno::LOOP || error == Errno::NOTDIR || error == Errno::MLINK
    }

    fn directory_flags() -> OFlags {
        DIRECTORY_ACCESS | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW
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
