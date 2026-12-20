//! Unpacks a speech model's archive and checks each member (RULE-207).

use crate::catalogue::{Voice, VoiceFile};
use crate::error::{io_at, not_cancelled, VoiceError, VoiceResult};
use crate::speech::{Member, Packed};
use crate::validate::file_name;
use bzip2::read::MultiBzDecoder;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

const CHUNK: usize = 64 * 1024;

/// The member an archive path names: a file directly inside the archive's top directory.
/// The returned name comes from `members`, so no archive path reaches the filesystem.
fn wanted(path: &Path, members: &[Member]) -> Option<&'static str> {
    let mut parts = path.components().filter(|part| *part != Component::CurDir);
    let (Some(Component::Normal(_)), Some(Component::Normal(name)), None) =
        (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    members
        .iter()
        .map(|member| member.name)
        .find(|member| *member == name)
}

/// The member `entry` holds; links and directories hold none.
fn member_of<R: Read>(
    entry: &tar::Entry<'_, R>,
    members: &[Member],
) -> io::Result<Option<&'static str>> {
    let is_file = entry.header().entry_type().is_file();
    Ok(wanted(&entry.path()?, members).filter(|_| is_file))
}

struct Unpacker<'a> {
    dir: &'a Path,
    members: &'a [Member],
    cancelled: &'a dyn Fn() -> bool,
}

impl Unpacker<'_> {
    fn extract(&self, archive: &Path) -> VoiceResult<()> {
        let file = File::open(archive).map_err(io_at(archive))?;
        let mut tar = tar::Archive::new(MultiBzDecoder::new(file));
        for entry in tar.entries().map_err(io_at(archive))? {
            not_cancelled(self.cancelled)?;
            let mut entry = entry.map_err(io_at(archive))?;
            if let Some(name) = member_of(&entry, self.members).map_err(io_at(archive))? {
                self.copy(&mut entry, archive, &self.dir.join(name))?;
            }
        }
        Ok(())
    }

    fn copy(&self, source: &mut impl Read, archive: &Path, target: &Path) -> VoiceResult<()> {
        let mut out = File::create(target).map_err(io_at(target))?;
        let mut buffer = vec![0u8; CHUNK];
        loop {
            not_cancelled(self.cancelled)?;
            let read = source.read(&mut buffer).map_err(io_at(archive))?;
            if read == 0 {
                return Ok(());
            }
            out.write_all(buffer.get(..read).unwrap_or_default())
                .map_err(io_at(target))?;
        }
    }

    fn verified(&self, member: &Member) -> VoiceResult<VoiceFile> {
        not_cancelled(self.cancelled)?;
        let path = self.dir.join(member.name);
        let size = fs::metadata(&path).map_err(io_at(&path))?.len();
        if !member.digest.matches(&path).map_err(io_at(&path))? {
            return Err(VoiceError::DigestMismatch(path));
        }
        Ok(VoiceFile {
            path: member.name.to_owned(),
            size,
            digest: member.digest.clone(),
        })
    }
}

fn archive_paths(dir: &Path, voice: &Voice) -> VoiceResult<Vec<PathBuf>> {
    voice
        .files
        .iter()
        .map(|file| file_name(&file.path).map(|name| dir.join(name)))
        .collect()
}

/// Replaces the downloaded archive in `dir` with its verified members, and returns the voice
/// as installed: listing those members as its files.
pub(crate) fn unpack(
    dir: &Path,
    voice: &Voice,
    packed: &Packed,
    cancelled: &dyn Fn() -> bool,
) -> VoiceResult<Voice> {
    let members = &packed.members;
    let unpacker = Unpacker {
        dir,
        members,
        cancelled,
    };
    let archives = archive_paths(dir, voice)?;
    archives
        .iter()
        .try_for_each(|archive| unpacker.extract(archive))?;
    let files = members
        .iter()
        .map(|member| unpacker.verified(member))
        .collect::<VoiceResult<_>>()?;
    not_cancelled(cancelled)?;
    // The archive goes last: a failed or cancelled unpack is retried without a new download.
    archives
        .iter()
        .try_for_each(|archive| fs::remove_file(archive).map_err(io_at(archive)))?;
    Ok(Voice {
        files,
        ..voice.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digest::Digest;

    fn named_by(path: &str) -> Option<&'static str> {
        let members = [Member {
            name: "tokens.txt",
            digest: Digest::Sha256(String::new()),
        }];
        wanted(Path::new(path), &members)
    }

    #[test]
    fn rule207_a_member_directly_inside_the_top_folder_is_wanted() {
        for path in ["top/tokens.txt", "./top/tokens.txt"] {
            assert_eq!(named_by(path), Some("tokens.txt"), "{path}");
        }
    }

    #[test]
    fn rule207_any_other_archive_path_is_ignored() {
        for path in [
            "../tokens.txt",
            "top/../tokens.txt",
            "/top/tokens.txt",
            "top/deep/tokens.txt",
            "tokens.txt",
            "top/other.txt",
        ] {
            assert_eq!(named_by(path), None, "{path}");
        }
    }
}
