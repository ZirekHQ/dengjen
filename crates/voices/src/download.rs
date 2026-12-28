//! Downloads a voice's files into its staging folder: resume, size and digest checks
//! (RULE-071, RULE-072, RULE-102, RULE-204).

use crate::catalogue::VoiceFile;
use crate::digest::sha256_hex;
use crate::error::{io_at, not_cancelled, not_found, VoiceError, VoiceResult};
use crate::progress::Reporter;
use crate::transport::{redacted, Response, Transport};
use crate::validate::{file_name, MAX_NAME_LEN};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

const CHUNK: usize = 64 * 1024;
/// The digest characters that tell apart the partial downloads of two versions of one file.
const TAG_LEN: usize = 16;

/// Deletes a link, never its target. Windows deletes a link to a folder only as a folder.
fn remove_link(path: &Path) -> std::io::Result<()> {
    fs::remove_file(path).or_else(|error| fs::remove_dir(path).map_err(|_| error))
}

fn discard(path: &Path) -> VoiceResult<()> {
    let removed = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => remove_link(path),
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        _ => fs::remove_file(path),
    };
    match removed {
        Err(error) if !not_found(&error) => Err(VoiceError::io(path, &error)),
        _ => Ok(()),
    }
}

/// Deletes `path` when it is a link, so that nothing is written or deleted through it.
pub(crate) fn discard_link(path: &Path) -> VoiceResult<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => remove_link(path).map_err(io_at(path)),
        _ => Ok(()),
    }
}

/// `<name>.<digest tag>.part`. A name too long for that suffix is replaced by its own hash.
pub(crate) fn part_name(name: &str, file: &VoiceFile) -> String {
    let suffix = format!(
        ".{}.part",
        file.digest.hex().get(..TAG_LEN).unwrap_or_default()
    );
    if name.len() + suffix.len() <= MAX_NAME_LEN {
        return format!("{name}{suffix}");
    }
    let hashed: String = sha256_hex(name.as_bytes()).chars().take(TAG_LEN).collect();
    format!("{hashed}{suffix}")
}

/// Deletes everything in the staging folder `dir` except the regular files that belong to `files`.
pub(crate) fn prune_staging(dir: &Path, files: &[VoiceFile]) -> VoiceResult<()> {
    let keep = files
        .iter()
        .map(|file| file_name(&file.path).map(|name| [part_name(name, file), name.to_owned()]))
        .collect::<VoiceResult<Vec<_>>>()?;
    let keep: HashSet<String> = keep.into_iter().flatten().collect();
    fs::read_dir(dir)
        .map_err(io_at(dir))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(io_at(dir))?
        .into_iter()
        .filter(|entry| {
            !entry.file_type().is_ok_and(|kind| kind.is_file())
                || !keep.contains(entry.file_name().to_string_lossy().as_ref())
        })
        .try_for_each(|entry| discard(&entry.path()))
}

fn encode_path(path: &str) -> String {
    path.bytes()
        .fold(String::with_capacity(path.len()), |mut out, byte| {
            if byte.is_ascii() {
                out.push(char::from(byte));
            } else {
                let _ = write!(out, "%{byte:02X}");
            }
            out
        })
}

/// Whether `path` already holds the verified file. Anything else there is deleted.
fn is_finished(path: &Path, file: &VoiceFile) -> VoiceResult<bool> {
    let len = match fs::metadata(path) {
        Err(error) if not_found(&error) => return Ok(false),
        other => other.map_err(io_at(path))?.len(),
    };
    if len == file.size && file.digest.matches(path).map_err(io_at(path))? {
        return Ok(true);
    }
    discard(path).map(|()| false)
}

/// The bytes already downloaded. A partial file longer than expected is deleted.
fn resumable_len(part: &Path, expected: u64) -> VoiceResult<u64> {
    match fs::metadata(part) {
        Ok(meta) if meta.len() <= expected => Ok(meta.len()),
        Ok(_) => discard(part).map(|()| 0),
        Err(error) if not_found(&error) => Ok(0),
        Err(error) => Err(VoiceError::io(part, &error)),
    }
}

fn open_part(part: &Path, append: bool) -> VoiceResult<File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(part)
        .map_err(io_at(part))
}

fn verify_digest(part: &Path, file: &VoiceFile) -> VoiceResult<()> {
    if file.digest.matches(part).map_err(io_at(part))? {
        return Ok(());
    }
    discard(part).and(Err(VoiceError::DigestMismatch(part.to_path_buf())))
}

/// Keeps a short part, so that the next install resumes it, and deletes a wrong one.
fn verify(part: &Path, file: &VoiceFile) -> VoiceResult<()> {
    let len = fs::metadata(part).map_err(io_at(part))?.len();
    match len.cmp(&file.size) {
        Ordering::Less => Err(VoiceError::Network(format!(
            "download ended after {len} of {} bytes",
            file.size
        ))),
        Ordering::Greater => discard(part).and(Err(VoiceError::SizeMismatch(part.to_path_buf()))),
        Ordering::Equal => verify_digest(part, file),
    }
}

/// One voice's download.
pub(crate) struct Downloader<'a, T> {
    pub(crate) transport: &'a T,
    pub(crate) files_base_url: &'a str,
    pub(crate) reporter: Reporter<'a>,
    pub(crate) cancelled: &'a dyn Fn() -> bool,
}

impl<T: Transport> Downloader<'_, T> {
    /// Puts the verified content of `file` in the staging folder `dir`.
    pub(crate) fn fetch(&mut self, dir: &Path, file: &VoiceFile) -> VoiceResult<()> {
        let name = file_name(&file.path)?;
        let done = dir.join(name);
        if is_finished(&done, file)? {
            self.reporter.add(file.size);
            return Ok(());
        }
        let part = dir.join(part_name(name, file));
        self.download(&part, file)?;
        verify(&part, file)?;
        fs::rename(&part, &done).map_err(io_at(&part))
    }

    fn url_of(&self, file: &VoiceFile) -> String {
        let base = self.files_base_url.trim_end_matches('/');
        format!("{base}/{}", encode_path(&file.path))
    }

    fn download(&mut self, part: &Path, file: &VoiceFile) -> VoiceResult<()> {
        let have = resumable_len(part, file.size)?;
        if have == file.size {
            // Creates the part of a zero-byte file, which no request ever writes.
            open_part(part, true)?;
            self.reporter.add(have);
            return Ok(());
        }
        let url = self.url_of(file);
        let Response { status, body, .. } = self.transport.get(&url, (have > 0).then_some(have))?;
        match status {
            206 => self.save(body, part, file, Some(have)),
            200 => self.save(body, part, file, None),
            416 if have > 0 => discard(part).and_then(|()| self.download(part, file)),
            _ => Err(VoiceError::Network(format!(
                "HTTP {status} for {}",
                redacted(&url)
            ))),
        }
    }

    fn save(
        &mut self,
        body: impl Read,
        part: &Path,
        file: &VoiceFile,
        resume_from: Option<u64>,
    ) -> VoiceResult<()> {
        let start = resume_from.unwrap_or(0);
        let wanted = file.size.saturating_sub(start);
        let out = open_part(part, resume_from.is_some())?;
        self.reporter.add(start);
        // One byte more than wanted is enough to tell that the file is too long.
        self.copy(body.take(wanted.saturating_add(1)), out, part, wanted)
    }

    fn copy(
        &mut self,
        mut body: impl Read,
        mut out: File,
        part: &Path,
        mut wanted: u64,
    ) -> VoiceResult<()> {
        let mut buffer = vec![0u8; CHUNK];
        loop {
            not_cancelled(self.cancelled)?;
            let read = body
                .read(&mut buffer)
                .map_err(|error| VoiceError::Network(error.to_string()))?;
            if read == 0 {
                return Ok(());
            }
            out.write_all(buffer.get(..read).unwrap_or_default())
                .map_err(io_at(part))?;
            self.reporter.add((read as u64).min(wanted));
            wanted = wanted.saturating_sub(read as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digest::Digest;

    struct Missing;

    impl Transport for Missing {
        fn get(&self, _: &str, _: Option<u64>) -> VoiceResult<Response> {
            Ok(Response {
                status: 404,
                content_range_total: None,
                body: Box::new(std::io::empty()),
            })
        }
    }

    #[test]
    fn an_http_error_is_reported_without_the_url_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let mut sink = |_: crate::manager::Progress| {};
        let mut downloader = Downloader {
            transport: &Missing,
            files_base_url: "https://u:secret@host/voices",
            reporter: Reporter::new(1, &mut sink),
            cancelled: &|| false,
        };
        assert_eq!(
            downloader.fetch(dir.path(), &file()),
            Err(VoiceError::Network(
                "HTTP 404 for https://host/voices/a".into()
            ))
        );
    }

    fn file() -> VoiceFile {
        VoiceFile {
            path: "a".into(),
            size: 1,
            digest: Digest::Sha256("0123456789abcdef".repeat(4)),
        }
    }

    #[test]
    fn rule103_a_part_name_keeps_the_name_while_the_suffix_fits() {
        let longest = "a".repeat(233);
        let kept = part_name(&longest, &file());
        assert_eq!(kept, format!("{longest}.0123456789abcdef.part"));
        assert_eq!(kept.len(), MAX_NAME_LEN);
    }

    #[test]
    fn rule103_a_longer_name_gives_a_short_part_name_that_still_tells_names_apart() {
        let (one, two) = ("a".repeat(234), format!("{}b", "a".repeat(233)));
        let (first, second) = (part_name(&one, &file()), part_name(&two, &file()));
        assert_eq!(first.len(), 38);
        assert!(first.ends_with(".0123456789abcdef.part"));
        assert_ne!(first, second);
    }

    #[test]
    fn a_path_is_percent_encoded_outside_ascii() {
        assert_eq!(encode_path("pt/tugão+1.onnx"), "pt/tug%C3%A3o+1.onnx");
    }
}
