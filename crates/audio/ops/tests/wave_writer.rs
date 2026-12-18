mod common;

use common::TempDir;
use dengjen_audio_ops::{
    write_wave_samples_to_buffer, write_wave_samples_to_file, WaveWriterError,
};
use std::io::{Cursor, Seek, SeekFrom, Write};
use std::path::Path;

const DATA: [i16; 5] = [0, 100, -100, 32767, -32768];
const OPEN_ERROR: &str =
    "could not open the RIFF/WAVE stream for writing: IO error: synthetic write failure";
const SAMPLE_ERROR: &str =
    "could not append a PCM sample to the WAVE stream: IO error: synthetic write failure";
const SYNC_ERROR: &str = "could not finalize the RIFF/WAVE chunk sizes: synthetic seek failure";

fn expected_wave(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
    let data_len = samples.len() as u32 * 2;
    let block_align = channels * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + data_len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((u32::from(block_align) * rate).to_le_bytes());
    bytes.extend(block_align.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data_len.to_le_bytes());
    bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    bytes
}

fn encode(samples: &[i16], rate: u32, channels: u32, width: u32) -> (Result<(), String>, Vec<u8>) {
    let mut bytes = Vec::new();
    let result = write_wave_samples_to_buffer(
        Cursor::new(&mut bytes),
        samples.iter(),
        rate,
        channels,
        width,
    )
    .map_err(|e| e.to_string());
    (result, bytes)
}

#[test]
fn rule108_exact_header_and_data_bytes() {
    let (result, bytes) = encode(&[1, -2], 22050, 1, 2);
    assert_eq!(result, Ok(()));
    let literal: [u8; 48] = [
        b'R', b'I', b'F', b'F', 40, 0, 0, 0, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ', 16, 0,
        0, 0, 1, 0, 1, 0, 0x22, 0x56, 0, 0, 0x44, 0xAC, 0, 0, 2, 0, 16, 0, b'd', b'a', b't', b'a',
        4, 0, 0, 0, 1, 0, 0xFE, 0xFF,
    ];
    assert_eq!(bytes, literal);
}

#[test]
fn rule108_rejects_an_incomplete_frame() {
    let (result, bytes) = encode(&DATA, 44100, 2, 2);
    let message = "5 samples do not fill whole frames of 2 channels".to_string();
    assert_eq!(result, Err(message));
    assert!(bytes.is_empty());
}

#[test]
fn rejects_more_samples_than_a_wav_file_can_hold() {
    let sample = 0i16;
    let mut bytes = Vec::new();
    let one_too_many = std::iter::repeat_n(&sample, 2_147_483_626);

    let error = write_wave_samples_to_buffer(Cursor::new(&mut bytes), one_too_many, 8000, 1, 2)
        .unwrap_err()
        .to_string();

    assert_eq!(
        error,
        "too many samples: a WAV file holds at most 2147483625"
    );
    assert!(bytes.is_empty());
}

#[test]
fn rule108_stereo_header_and_data() {
    let (result, bytes) = encode(&DATA[..4], 44100, 2, 2);
    assert_eq!(result, Ok(()));
    assert_eq!(bytes, expected_wave(&DATA[..4], 44100, 2));
}

#[test]
fn rule108_empty_samples_write_a_44_byte_header() {
    let (result, bytes) = encode(&[], 8000, 1, 2);
    assert_eq!(result, Ok(()));
    assert_eq!(bytes.len(), 44);
    assert_eq!(bytes, expected_wave(&[], 8000, 1));
}

#[test]
fn rule108_rejects_sample_widths_other_than_two() {
    for width in [0, 1, 3, 4] {
        let (result, bytes) = encode(&[0], 22050, 1, width);
        let message =
            format!("unsupported sample width {width}: samples are written as 16-bit PCM");
        assert_eq!(result, Err(message));
        assert!(bytes.is_empty());
    }
}

#[test]
fn rule108_rejects_zero_and_oversized_channel_counts() {
    for channels in [0, 32_768, 65_535, 65_536, u32::MAX] {
        let (result, bytes) = encode(&[0], 22050, channels, 2);
        let message = format!("unsupported channel count {channels}: expected 1..=32767");
        assert_eq!(result, Err(message));
        assert!(bytes.is_empty());
    }
}

#[test]
fn rule108_sample_width_is_checked_before_channels() {
    let (result, _) = encode(&[0], 22050, 0, 4);
    assert!(result.unwrap_err().contains("sample width"));
}

#[test]
fn rule108_largest_channel_count_with_a_16_bit_block_align() {
    let (result, bytes) = encode(&[], 8000, 32767, 2);
    assert_eq!(result, Ok(()));
    assert_eq!(bytes, expected_wave(&[], 8000, 32767));
}

#[test]
fn rule108_rejects_sample_rates_the_header_cannot_express() {
    let cases = [
        (0, 1, 2_147_483_647u32),
        (2_147_483_648, 1, 2_147_483_647),
        (u32::MAX, 2, 1_073_741_823),
    ];
    for (rate, channels, max) in cases {
        let (result, bytes) = encode(&[0], rate, channels, 2);
        let message = format!("unsupported sample rate {rate}: expected 1..={max}");
        assert_eq!(result, Err(message));
        assert!(bytes.is_empty());
    }
}

#[test]
fn rule108_largest_sample_rate_is_written() {
    let (result, bytes) = encode(&[], 2_147_483_647, 1, 2);
    assert_eq!(result, Ok(()));
    assert_eq!(bytes, expected_wave(&[], 2_147_483_647, 1));
}

#[test]
fn rule108_rejects_a_stream_that_is_not_at_its_start() {
    let mut cursor = Cursor::new(vec![0xAAu8; 100]);
    cursor.set_position(50);
    let error = write_wave_samples_to_buffer(&mut cursor, [7i16].iter(), 8000, 1, 2).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the WAVE stream must start at position 0, not 50"
    );
    assert_eq!(cursor.position(), 50);
    assert_eq!(cursor.into_inner(), vec![0xAAu8; 100]);
}

struct Unseekable;

impl Write for Unseekable {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        panic!("nothing may be written")
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for Unseekable {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::other("synthetic seek failure"))
    }
}

#[test]
fn rule108_stream_position_failure() {
    let error = write_wave_samples_to_buffer(Unseekable, DATA.iter(), 22050, 1, 2).unwrap_err();
    assert_eq!(
        error.to_string(),
        "could not read the WAVE stream position: synthetic seek failure"
    );
}

struct FailingWriter {
    sink: Cursor<Vec<u8>>,
    max_bytes_before_failure: u64,
    fail_seeks: bool,
}

impl Write for FailingWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.sink.get_ref().len() as u64 >= self.max_bytes_before_failure {
            return Err(std::io::Error::other("synthetic write failure"));
        }
        self.sink.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.sink.flush()
    }
}

impl Seek for FailingWriter {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        if self.fail_seeks && pos != SeekFrom::Current(0) {
            return Err(std::io::Error::other("synthetic seek failure"));
        }
        self.sink.seek(pos)
    }
}

fn failure(max_bytes_before_failure: u64, fail_seeks: bool) -> String {
    let writer = FailingWriter {
        sink: Cursor::new(Vec::new()),
        max_bytes_before_failure,
        fail_seeks,
    };
    write_wave_samples_to_buffer(writer, DATA.iter(), 22050, 1, 2)
        .unwrap_err()
        .to_string()
}

#[test]
fn rule108_stream_open_failure() {
    assert_eq!(failure(0, false), OPEN_ERROR);
}

#[test]
fn rule108_sample_write_failure() {
    assert_eq!(failure(44, false), SAMPLE_ERROR);
    assert_eq!(failure(46, false), SAMPLE_ERROR);
}

#[test]
fn rule108_header_sync_failure() {
    assert_eq!(failure(u64::MAX, true), SYNC_ERROR);
}

#[test]
fn rule108_error_is_a_std_error() {
    let error: WaveWriterError =
        write_wave_samples_to_buffer(Cursor::new(Vec::new()), DATA.iter(), 22050, 1, 4)
            .unwrap_err();
    let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(error);
    assert!(boxed.source().is_none());
}

#[test]
fn rule155_success_leaves_only_the_destination() {
    let dir = TempDir::new();
    let path = dir.path().join("out.wav");
    write_wave_samples_to_file(&path, DATA.iter(), 22050, 1, 2).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        expected_wave(&DATA, 22050, 1)
    );
    assert_eq!(dir.entries(), ["out.wav"]);
}

#[test]
fn rule155_success_replaces_an_existing_file() {
    let dir = TempDir::new();
    let path = dir.path().join("out.wav");
    std::fs::write(&path, vec![9u8; 500]).unwrap();
    write_wave_samples_to_file(&path, DATA.iter(), 22050, 1, 2).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        expected_wave(&DATA, 22050, 1)
    );
    assert_eq!(dir.entries(), ["out.wav"]);
}

#[test]
fn rule155_rejected_format_keeps_the_existing_file() {
    let dir = TempDir::new();
    let path = dir.path().join("out.wav");
    std::fs::write(&path, b"old").unwrap();
    for (channels, width) in [(0, 2), (1, 4)] {
        assert!(write_wave_samples_to_file(&path, DATA.iter(), 22050, channels, width).is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(dir.entries(), ["out.wav"]);
}

#[test]
fn rule155_failed_rename_removes_the_temp_file() {
    let dir = TempDir::new();
    let path = dir.path().join("out.wav");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("keep"), b"old").unwrap();
    let message = write_wave_samples_to_file(&path, DATA.iter(), 22050, 1, 2)
        .unwrap_err()
        .to_string();
    let prefix = format!("could not finalize wave file `{}`: ", path.display());
    assert!(message.starts_with(&prefix), "{message}");
    assert_eq!(dir.entries(), ["out.wav"]);
    assert_eq!(std::fs::read(path.join("keep")).unwrap(), b"old");
}

#[test]
fn rule155_existing_temp_file_is_never_overwritten() {
    let dir = TempDir::new();
    let path = dir.path().join("out.wav");
    std::fs::write(&path, b"old").unwrap();
    let planted: Vec<_> = (0..1000)
        .map(|n| {
            dir.path()
                .join(format!(".out.wav.{}.{n}.tmp", std::process::id()))
        })
        .collect();
    planted
        .iter()
        .for_each(|temp| std::fs::write(temp, b"planted").unwrap());

    let message = write_wave_samples_to_file(&path, DATA.iter(), 22050, 1, 2)
        .unwrap_err()
        .to_string();

    assert!(
        message.starts_with("could not create wave file `"),
        "{message}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(dir.entries().len(), 1001);
    assert!(planted
        .iter()
        .all(|t| std::fs::read(t).unwrap() == b"planted"));
}

fn temp_path_from_failure(path: &Path) -> String {
    let message = write_wave_samples_to_file(path, DATA.iter(), 22050, 1, 2)
        .unwrap_err()
        .to_string();
    let rest = message
        .strip_prefix("could not create wave file `")
        .unwrap_or_else(|| panic!("{message}"));
    rest[..rest.find("`: ").unwrap()].to_string()
}

#[test]
fn rule155_missing_parent_fails_with_a_unique_temp_sibling_each_time() {
    let dir = TempDir::new();
    let path = dir.path().join("missing").join("out.wav");
    let first = temp_path_from_failure(&path);
    let second = temp_path_from_failure(&path);
    assert_ne!(first, second);
    for temp in [first, second] {
        let temp = Path::new(&temp);
        assert_eq!(temp.parent(), path.parent());
        let name = temp.file_name().unwrap().to_str().unwrap();
        let counter = name
            .strip_prefix(&format!(".out.wav.{}.", std::process::id()))
            .and_then(|rest| rest.strip_suffix(".tmp"))
            .unwrap_or_else(|| panic!("{name}"));
        assert!(counter.parse::<u64>().is_ok(), "{name}");
    }
    assert!(dir.entries().is_empty());
}

#[test]
fn rule155_concurrent_writes_to_one_destination_do_not_corrupt_it() {
    let dir = TempDir::new();
    let path = dir.path().join("shared.wav");
    let results: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| write_wave_samples_to_file(&path, DATA.iter(), 22050, 1, 2)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        expected_wave(&DATA, 22050, 1)
    );
    assert_eq!(dir.entries(), ["shared.wav"]);
}

#[cfg(unix)]
#[test]
fn rule155_read_only_directory_preserves_the_existing_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new();
    let path = dir.path().join("existing.wav");
    std::fs::write(&path, b"pre-existing content").unwrap();
    let mode = |bits| std::fs::Permissions::from_mode(bits);
    std::fs::set_permissions(dir.path(), mode(0o555)).unwrap();
    let bypasses = std::fs::write(dir.path().join("root_probe"), b"").is_ok();

    let result = write_wave_samples_to_file(&path, DATA.iter(), 22050, 1, 2);

    std::fs::set_permissions(dir.path(), mode(0o755)).unwrap();
    if bypasses {
        eprintln!("skipping: this process bypasses directory permissions (likely root)");
        return;
    }
    assert!(result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"pre-existing content");
    assert_eq!(dir.entries(), ["existing.wav"]);
}

#[cfg(target_os = "linux")]
#[test]
fn rule155_temp_file_that_cannot_be_created_errors() {
    let probe = Path::new("/dev/.dengjen_audio_ops_root_probe");
    let denied = std::fs::File::create_new(probe)
        .err()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied);
    if !denied {
        let _ = std::fs::remove_file(probe);
        eprintln!("skipping: /dev is not proven read-only, so /dev/full could be replaced");
        return;
    }
    let message = write_wave_samples_to_file(Path::new("/dev/full"), DATA.iter(), 22050, 1, 2)
        .unwrap_err()
        .to_string();
    assert!(
        message.starts_with("could not create wave file `/dev/.full."),
        "{message}"
    );
}
