use crate::catalogue::{Voice, VoiceFile};
use crate::error::{io_at, VoiceError, VoiceResult};
use crate::speech::{Member, Packed};
use crate::validate::file_name;
use bzip2::read::MultiBzDecoder;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

const CHUNK: usize = 64 * 1024;

/// The member an archive path names: a file directly inside the archive's top directory.
/// The returned name comes from `members`, so no archive path reaches the filesystem.
fn wanted(path: &Path, members: &[Member]) -> Option<&'static str> {
    let mut parts = path.components().filter(|part| *part != Component::CurDir);
    let name = match (parts.next(), parts.next(), parts.next()) {
        (Some(Component::Normal(_)), Some(Component::Normal(name)), None) => name.to_str()?,
        _ => return None,
    };
    members
        .iter()
        .find(|member| member.name == name)
        .map(|member| member.name)
}

fn copy(
    source: &mut impl Read,
    archive: &Path,
    target: &Path,
    cancelled: &dyn Fn() -> bool,
) -> VoiceResult<()> {
    let mut out = File::create(target).map_err(io_at(target))?;
    let mut buffer = vec![0u8; CHUNK];
    loop {
        if cancelled() {
            return Err(VoiceError::Cancelled);
        }
        let read = source.read(&mut buffer).map_err(io_at(archive))?;
        if read == 0 {
            return Ok(());
        }
        out.write_all(buffer.get(..read).unwrap_or_default())
            .map_err(io_at(target))?;
    }
}

/// The member `entry` holds; links and directories hold none.
fn member_of<R: Read>(
    entry: &tar::Entry<'_, R>,
    members: &[Member],
) -> std::io::Result<Option<&'static str>> {
    let is_file = entry.header().entry_type().is_file();
    Ok(wanted(&entry.path()?, members).filter(|_| is_file))
}

fn extract(
    archive: &Path,
    dir: &Path,
    members: &[Member],
    cancelled: &dyn Fn() -> bool,
) -> VoiceResult<()> {
    let file = File::open(archive).map_err(io_at(archive))?;
    let mut tar = tar::Archive::new(MultiBzDecoder::new(file));
    for entry in tar.entries().map_err(io_at(archive))? {
        if cancelled() {
            return Err(VoiceError::Cancelled);
        }
        let mut entry = entry.map_err(io_at(archive))?;
        if let Some(name) = member_of(&entry, members).map_err(io_at(archive))? {
            copy(&mut entry, archive, &dir.join(name), cancelled)?;
        }
    }
    Ok(())
}

fn verified(dir: &Path, member: &Member) -> VoiceResult<VoiceFile> {
    let path = dir.join(member.name);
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

fn not_cancelled(cancelled: &dyn Fn() -> bool) -> VoiceResult<()> {
    if cancelled() {
        Err(VoiceError::Cancelled)
    } else {
        Ok(())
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
    let archives = archive_paths(dir, voice)?;
    archives
        .iter()
        .try_for_each(|archive| extract(archive, dir, &packed.members, cancelled))?;
    let files = packed
        .members
        .iter()
        .map(|member| not_cancelled(cancelled).and_then(|()| verified(dir, member)))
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
