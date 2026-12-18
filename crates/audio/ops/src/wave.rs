use riff_wave::WaveWriter;
use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::{self, Cursor, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug)]
pub struct WaveWriterError(String);

impl Error for WaveWriterError {}

impl fmt::Display for WaveWriterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const SAMPLE_WIDTH: u32 = 2;
/// The WAV block align field (`channels * SAMPLE_WIDTH`) is 16-bit.
const MAX_CHANNELS: u16 = u16::MAX / 2;
const HEADER_BYTES: u32 = 44;
/// The encoder limits the whole file, header included, to `u32::MAX` bytes.
const MAX_SAMPLES: usize = ((u32::MAX - HEADER_BYTES) / SAMPLE_WIDTH) as usize;
/// Counts chars, not bytes: at 4 bytes each, a temporary file name stays below the 255-byte limit
/// of common file systems.
const TEMP_STEM_CHARS: usize = 48;

pub(crate) fn fail(message: impl Into<String>) -> WaveWriterError {
    WaveWriterError(message.into())
}

// Rejects every format the WAV header cannot express.
fn channel_count(
    sample_rate: u32,
    num_channels: u32,
    sample_width: u32,
) -> Result<u16, WaveWriterError> {
    if sample_width != SAMPLE_WIDTH {
        return Err(fail(format!(
            "unsupported sample width {sample_width}: samples are written as 16-bit PCM"
        )));
    }
    let channels = u16::try_from(num_channels)
        .ok()
        .filter(|channels| (1..=MAX_CHANNELS).contains(channels))
        .ok_or_else(|| {
            fail(format!(
                "unsupported channel count {num_channels}: expected 1..={MAX_CHANNELS}"
            ))
        })?;
    check_byte_rate(sample_rate, u32::from(channels) * SAMPLE_WIDTH)?;
    Ok(channels)
}

fn check_byte_rate(sample_rate: u32, frame_bytes: u32) -> Result<(), WaveWriterError> {
    let max = u32::MAX / frame_bytes;
    if (1..=max).contains(&sample_rate) {
        return Ok(());
    }
    Err(fail(format!(
        "unsupported sample rate {sample_rate}: expected 1..={max}"
    )))
}

// The header sizes are patched at absolute offsets, so the stream must be at its start.
fn check_at_start(buffer: &mut impl Seek) -> Result<(), WaveWriterError> {
    let position = buffer
        .stream_position()
        .map_err(|source| fail(format!("could not read the WAVE stream position: {source}")))?;
    if position == 0 {
        return Ok(());
    }
    Err(fail(format!(
        "the WAVE stream must start at position 0, not {position}"
    )))
}

fn too_many_samples(max: usize) -> WaveWriterError {
    fail(format!("too many samples: a WAV file holds at most {max}"))
}

fn reserve(samples: &mut Vec<i16>, additional: usize) -> Result<(), WaveWriterError> {
    samples
        .try_reserve(additional)
        .map_err(|source| fail(format!("could not hold the samples in memory: {source}")))
}

fn collect_bounded<'a>(
    samples: impl Iterator<Item = &'a i16>,
    max: usize,
) -> Result<Vec<i16>, WaveWriterError> {
    let expected = samples.size_hint().0;
    if expected > max {
        return Err(too_many_samples(max));
    }
    let mut collected = Vec::new();
    reserve(&mut collected, expected)?;
    for &sample in samples {
        if collected.len() == max {
            return Err(too_many_samples(max));
        }
        reserve(&mut collected, 1)?;
        collected.push(sample);
    }
    Ok(collected)
}

fn whole_frames<'a>(
    samples: impl Iterator<Item = &'a i16>,
    channels: u16,
) -> Result<Vec<i16>, WaveWriterError> {
    let samples = collect_bounded(samples, MAX_SAMPLES)?;
    if samples.len().is_multiple_of(usize::from(channels)) {
        return Ok(samples);
    }
    Err(fail(format!(
        "{} samples do not fill whole frames of {channels} channels",
        samples.len()
    )))
}

/// Writes `samples` to `buffer` as a 16-bit PCM WAV stream.
///
/// Returns an error before writing unless `sample_width` is 2, `num_channels` is in `1..=32767`,
/// `sample_rate` is at least 1 with a byte rate that fits in `u32`, `buffer` is at position 0, and
/// `samples` fill whole frames and number at most 2147483625. Also returns an error if the samples
/// cannot be held in memory or writing fails.
pub fn write_wave_samples_to_buffer<'a, I, B>(
    buffer: B,
    samples: I,
    sample_rate: u32,
    num_channels: u32,
    sample_width: u32,
) -> Result<(), WaveWriterError>
where
    I: Iterator<Item = &'a i16>,
    B: Seek + Write,
{
    let channels = channel_count(sample_rate, num_channels, sample_width)?;
    let mut buffer = buffer;
    check_at_start(&mut buffer)?;
    let samples = whole_frames(samples, channels)?;
    encode(buffer, &samples, sample_rate, channels)
}

fn encode(
    buffer: impl Seek + Write,
    samples: &[i16],
    sample_rate: u32,
    channels: u16,
) -> Result<(), WaveWriterError> {
    let bits = (SAMPLE_WIDTH * 8) as u16;
    let mut writer = WaveWriter::new(channels, sample_rate, bits, buffer).map_err(|source| {
        fail(format!(
            "could not open the RIFF/WAVE stream for writing: {source}"
        ))
    })?;
    for &sample in samples {
        writer.write_sample_i16(sample).map_err(|source| {
            fail(format!(
                "could not append a PCM sample to the WAVE stream: {source}"
            ))
        })?;
    }
    writer.sync_header().map_err(|source| {
        fail(format!(
            "could not finalize the RIFF/WAVE chunk sizes: {source}"
        ))
    })
}

/// Room for the whole file of `samples` samples, so that encoding never grows the buffer.
fn file_buffer(samples: usize) -> Result<Vec<u8>, WaveWriterError> {
    let bytes = HEADER_BYTES as usize + samples * SAMPLE_WIDTH as usize;
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(bytes)
        .map_err(|source| fail(format!("could not hold the WAV file in memory: {source}")))?;
    Ok(buffer)
}

/// Saves `samples` as a WAV file at `path`, with the format limits of
/// [`write_wave_samples_to_buffer`].
///
/// Returns an error if the samples or the encoded file cannot be held in memory, or if writing
/// fails.
///
/// A reader sees the old file or the complete new one. The data is synced to disk before the
/// rename; the directory is not synced.
pub fn write_wave_samples_to_file<'a, I>(
    path: &Path,
    samples: I,
    sample_rate: u32,
    num_channels: u32,
    sample_width: u32,
) -> Result<(), WaveWriterError>
where
    I: Iterator<Item = &'a i16>,
{
    let channels = channel_count(sample_rate, num_channels, sample_width)?;
    let samples = whole_frames(samples, channels)?;
    let mut encoded = file_buffer(samples.len())?;
    encode(Cursor::new(&mut encoded), &samples, sample_rate, channels)?;
    replace_file(path, &encoded)
}

fn replace_file(path: &Path, contents: &[u8]) -> Result<(), WaveWriterError> {
    replace_file_with(path, |file| write_synced(file, contents))
}

fn replace_file_with(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), WaveWriterError> {
    let temp = temp_sibling(path);
    let mut file = create_new(&temp)?;
    let written = write(&mut file);
    drop(file);
    written
        .map_err(|source| discard(&temp, "could not write wave bytes to", &temp, &source))
        .and_then(|()| {
            std::fs::rename(&temp, path)
                .map_err(|source| discard(&temp, "could not finalize wave file", path, &source))
        })
}

fn create_new(path: &Path) -> Result<File, WaveWriterError> {
    File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|source| {
            fail(format!(
                "could not create wave file `{}`: {source}",
                path.display()
            ))
        })
}

fn write_synced(file: &mut File, contents: &[u8]) -> io::Result<()> {
    file.write_all(contents)?;
    file.sync_all()
}

fn discard(temp: &Path, action: &str, subject: &Path, source: &io::Error) -> WaveWriterError {
    let cleanup = std::fs::remove_file(temp)
        .err()
        .map_or_else(String::new, |error| {
            format!("; could not remove `{}`: {error}", temp.display())
        });
    fail(format!(
        "{action} `{}`: {source}{cleanup}",
        subject.display()
    ))
}

/// A hidden name next to `path`, unique per process and call, so the rename stays on one volume.
fn temp_sibling(path: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let stem: String = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .take(TEMP_STEM_CHARS)
        .collect();
    path.with_file_name(format!(".{stem}.{}.{unique}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_dir() -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("dengjen-wave-{}-{nanos}", std::process::id());
        let dir = temp_sibling(&std::env::temp_dir().join(name));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn rule155_failed_write_keeps_the_old_file_and_removes_the_temp_file() {
        let dir = fresh_dir();
        let path = dir.join("out.wav");
        std::fs::write(&path, b"old").unwrap();

        let error = replace_file_with(&path, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("disk full"))
        })
        .unwrap_err()
        .to_string();

        assert!(
            error.starts_with("could not write wave bytes to `"),
            "{error}"
        );
        assert!(error.ends_with("disk full"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn collection_stops_at_the_limit_when_the_length_is_unknown() {
        let data = [1i16, 2, 3];
        let unsized_samples = || data.iter().filter(|_| true);

        assert_eq!(collect_bounded(unsized_samples(), 3).unwrap(), data);
        assert_eq!(
            collect_bounded(unsized_samples(), 2)
                .unwrap_err()
                .to_string(),
            "too many samples: a WAV file holds at most 2"
        );
    }

    #[test]
    fn a_file_that_does_not_fit_in_memory_is_an_error() {
        let error = file_buffer(isize::MAX as usize / 2)
            .unwrap_err()
            .to_string();

        assert!(
            error.starts_with("could not hold the WAV file in memory: "),
            "{error}"
        );
    }

    #[test]
    fn failed_cleanup_is_reported_after_the_first_failure() {
        let dir = fresh_dir();
        let missing = dir.join("missing");
        let source = io::Error::other("disk full");

        let error = discard(&missing, "could not write wave bytes to", &missing, &source);

        let message = error.to_string();
        let expected = format!("disk full; could not remove `{}`: ", missing.display());
        assert!(message.contains(&expected), "{message}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn temp_name_stays_short_for_a_long_destination_name() {
        let dir = fresh_dir();
        let path = dir.join(format!("{}.wav", "é".repeat(120)));

        replace_file(&path, b"data").unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        assert!(temp_sibling(&path).file_name().unwrap().len() < 255);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
