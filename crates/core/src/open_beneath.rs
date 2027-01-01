//! Opening a file beneath a root directory and a chain of folders (SEC-005). On Unix no symlink,
//! swapped at any moment, leads a folder out of the one before it, or the file out of the last
//! folder; elsewhere a narrow window remains. `Ok(None)` means that a path leaves its directory.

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

    /// Lost swap races that one walk retries; one more fails the walk with `ELOOP`. A retry
    /// follows no link, so it does not count towards [`MAX_LINK_HOPS`].
    const MAX_RACE_RETRIES: u16 = 1000;

    /// The access a walk needs on a directory: search permission on Linux and Android,
    /// read permission elsewhere.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const DIRECTORY_ACCESS: OFlags = OFlags::PATH;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const DIRECTORY_ACCESS: OFlags = OFlags::RDONLY;

    /// Walks each folder and then `relative`, one component at a time from an open handle on the
    /// directory before it, never letting the kernel follow a symlink. A symlink is read and
    /// followed only while its target stays beneath that directory; an absolute target counts as
    /// beneath when one of its leading directories is the directory itself, under any name. The
    /// opened file must be a regular file.
    pub(crate) fn open_beneath(
        root: &Path,
        folders: &[String],
        relative: &str,
    ) -> io::Result<Option<File>> {
        let mut walk = Walk::new(root)?;
        for folder in folders {
            match walk.into_directory(Path::new(folder))? {
                Some(directory) => walk = Walk::beneath(directory),
                None => return Ok(None),
            }
        }
        let relative = Path::new(relative);
        walk.push_front(relative, names_directory(relative));
        walk.run()
    }

    struct Walk {
        base: OwnedFd,
        dirs: Vec<OwnedFd>,
        pending: VecDeque<OsString>,
        hops: u8,
        retries: u16,
    }

    enum Step {
        Continue,
        Escapes,
        Opened(OwnedFd),
    }

    impl Walk {
        fn new(base_dir: &Path) -> io::Result<Self> {
            let base_flags = DIRECTORY_ACCESS | OFlags::DIRECTORY | OFlags::CLOEXEC;
            let base = openat(CWD, base_dir, base_flags, Mode::empty())?;
            Ok(Self::beneath(base))
        }

        fn beneath(base: OwnedFd) -> Self {
            Self {
                base,
                dirs: Vec::new(),
                pending: VecDeque::new(),
                hops: MAX_LINK_HOPS,
                retries: MAX_RACE_RETRIES,
            }
        }

        fn run(&mut self) -> io::Result<Option<File>> {
            match self.advance()? {
                Step::Continue => Err(io::Error::from(Errno::ISDIR)),
                Step::Escapes => Ok(None),
                Step::Opened(fd) => regular_file(fd).map(Some),
            }
        }

        /// Walks to the directory at `relative` and gives its handle.
        fn into_directory(mut self, relative: &Path) -> io::Result<Option<OwnedFd>> {
            self.push_front(relative, true);
            match self.advance()? {
                Step::Continue => Ok(Some(self.dirs.pop().unwrap_or(self.base))),
                Step::Escapes => Ok(None),
                Step::Opened(_) => Err(io::Error::from(Errno::NOTDIR)),
            }
        }

        /// Steps until the walk ends. `Step::Continue` means that it ended at a directory.
        fn advance(&mut self) -> io::Result<Step> {
            while let Some(name) = self.pending.pop_front() {
                match self.step(&name)? {
                    Step::Continue => {}
                    end => return Ok(end),
                }
            }
            Ok(Step::Continue)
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
            self.hops = self.hops.checked_sub(1).ok_or(Errno::LOOP)?;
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
            self.retries = self.retries.checked_sub(1).ok_or(Errno::LOOP)?;
            self.pending.push_front(name.to_os_string());
            Ok(Step::Continue)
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

    #[cfg(test)]
    mod tests {
        use super::{Errno, Walk, MAX_LINK_HOPS};
        use std::ffi::OsStr;
        use std::fs;
        use std::io::{self, Read};
        use std::os::unix::fs::symlink;
        use std::path::Path;

        fn lose_races(walk: &mut Walk, name: &OsStr, count: u32) -> io::Result<()> {
            (0..count).try_for_each(|_| {
                walk.retry(name)?;
                walk.pending.clear();
                Ok(())
            })
        }

        #[test]
        fn sec005_lost_races_leave_every_link_hop_available() {
            let base = tempfile::tempdir().unwrap();
            fs::write(base.path().join("link0"), b"INSIDE").unwrap();
            for hop in 1..=MAX_LINK_HOPS {
                symlink(
                    format!("link{}", hop - 1),
                    base.path().join(format!("link{hop}")),
                )
                .unwrap();
            }
            let last = format!("link{MAX_LINK_HOPS}");
            let mut walk = Walk::new(base.path()).unwrap();

            lose_races(&mut walk, OsStr::new(&last), u32::from(MAX_LINK_HOPS) + 1).unwrap();
            walk.push_front(Path::new(&last), false);

            let mut content = Vec::new();
            let mut file = walk.run().unwrap().unwrap();
            file.read_to_end(&mut content).unwrap();
            assert_eq!(content, b"INSIDE");
        }

        #[test]
        fn sec005_races_that_never_end_stop_with_an_error() {
            let base = tempfile::tempdir().unwrap();
            let mut walk = Walk::new(base.path()).unwrap();

            let error = lose_races(&mut walk, OsStr::new("model.bin"), 100_000).unwrap_err();

            assert_eq!(Errno::from_io_error(&error), Some(Errno::LOOP));
        }
    }
}

#[cfg(not(unix))]
mod portable {
    use crate::confined_path::{lexically_confined, resolve_within, ResolveWithinError};
    use same_file::Handle;
    use std::fs::{self, File};
    use std::io;
    use std::path::{Path, PathBuf};

    /// Opens the file once, then accepts it only when the opened file is the file at the
    /// canonical path beneath the canonical chain of folders. A swap between the canonical
    /// lookup and its identity check is not ruled out on this platform.
    pub(crate) fn open_beneath(
        root: &Path,
        folders: &[String],
        relative: &str,
    ) -> io::Result<Option<File>> {
        let Some(base) = canonical_folder(root, folders)? else {
            return Ok(None);
        };
        let joined = match resolve_within(&base, relative) {
            Ok(joined) => joined,
            Err(ResolveWithinError::Unresolvable { source, .. }) => return Err(source),
            Err(ResolveWithinError::Escapes(_)) => return Ok(None),
        };
        let opened = Handle::from_file(File::open(joined)?)?;
        match canonical_folder(root, folders)? {
            Some(base) if opened_file_is_inside(&base, relative, &opened)? => regular_file(&opened),
            _ => Ok(None),
        }
    }

    /// The canonical path of the last folder, or `None` when a folder leaves the one before it.
    fn canonical_folder(root: &Path, folders: &[String]) -> io::Result<Option<PathBuf>> {
        let mut base = fs::canonicalize(root)?;
        for folder in folders {
            let next = canonical_beneath(&base, folder)?;
            if !next.starts_with(&base) {
                return Ok(None);
            }
            base = next;
        }
        Ok(Some(base))
    }

    fn canonical_beneath(base: &Path, relative: &str) -> io::Result<PathBuf> {
        fs::canonicalize(lexically_confined(base, relative).map_err(io::Error::other)?)
    }

    fn regular_file(opened: &Handle) -> io::Result<Option<File>> {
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

    fn opened_file_is_inside(base: &Path, relative: &str, opened: &Handle) -> io::Result<bool> {
        let canonical = canonical_beneath(base, relative)?;
        Ok(canonical.starts_with(base) && Handle::from_path(&canonical)? == *opened)
    }
}
