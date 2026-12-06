#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

pub mod catalogue;
#[cfg(feature = "engine")]
mod engine;

#[cfg(feature = "engine")]
pub use engine::{Recognizer, RecognizerConfig};

use sha2::{Digest, Sha256};
use std::fmt::{self, Write as _};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MODEL_FILE: &str = "model.int8.onnx";
pub const TOKENS_FILE: &str = "tokens.txt";

#[derive(Debug, PartialEq, Eq)]
pub enum SttError {
    MissingModelFile(PathBuf),
    ModelLoad(PathBuf),
    Unreadable(PathBuf),
    ChecksumMismatch(PathBuf),
    InvalidAudio(&'static str),
    Decode,
}

impl fmt::Display for SttError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingModelFile(path) => write!(f, "model file not found: {}", path.display()),
            Self::ModelLoad(dir) => write!(f, "failed to load the model in {}", dir.display()),
            Self::Unreadable(path) => write!(f, "cannot read {}", path.display()),
            Self::ChecksumMismatch(path) => write!(f, "checksum mismatch for {}", path.display()),
            Self::InvalidAudio(reason) => write!(f, "invalid audio: {reason}"),
            Self::Decode => f.write_str("recognition produced no result"),
        }
    }
}

impl std::error::Error for SttError {}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn sha256_hex(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hex(&hasher.finalize())),
            n => hasher.update(buffer.get(..n).unwrap_or_default()),
        }
    }
}

fn verify_file(path: PathBuf, expected_sha256: &str) -> Result<(), SttError> {
    let actual = sha256_hex(&path).map_err(|_| SttError::Unreadable(path.clone()))?;
    actual
        .eq_ignore_ascii_case(expected_sha256.trim())
        .then_some(())
        .ok_or(SttError::ChecksumMismatch(path))
}

/// Checks that `model_dir`'s [`MODEL_FILE`] hashes to `expected_sha256` (hex, case-insensitive).
pub fn verify_model(model_dir: &Path, expected_sha256: &str) -> Result<(), SttError> {
    verify_file(model_dir.join(MODEL_FILE), expected_sha256)
}

/// Checks that `model_dir`'s [`TOKENS_FILE`] hashes to `expected_sha256` (hex, case-insensitive).
pub fn verify_tokens(model_dir: &Path, expected_sha256: &str) -> Result<(), SttError> {
    verify_file(model_dir.join(TOKENS_FILE), expected_sha256)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn verify_model_accepts_a_matching_digest_in_any_case() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MODEL_FILE), b"").unwrap();
        assert_eq!(verify_model(dir.path(), EMPTY_SHA256), Ok(()));
        assert_eq!(
            verify_model(dir.path(), &EMPTY_SHA256.to_uppercase()),
            Ok(())
        );
    }

    #[test]
    fn verify_model_rejects_other_content() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MODEL_FILE), b"x").unwrap();
        assert_eq!(
            verify_model(dir.path(), EMPTY_SHA256),
            Err(SttError::ChecksumMismatch(dir.path().join(MODEL_FILE)))
        );
    }

    #[test]
    fn verify_model_reports_a_missing_file_as_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            verify_model(dir.path(), EMPTY_SHA256),
            Err(SttError::Unreadable(dir.path().join(MODEL_FILE)))
        );
    }

    #[test]
    fn verify_tokens_checks_the_tokens_file_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(TOKENS_FILE), b"").unwrap();
        std::fs::write(dir.path().join(MODEL_FILE), b"x").unwrap();
        assert_eq!(verify_tokens(dir.path(), EMPTY_SHA256), Ok(()));
        assert_eq!(
            verify_model(dir.path(), EMPTY_SHA256),
            Err(SttError::ChecksumMismatch(dir.path().join(MODEL_FILE)))
        );
    }

    #[test]
    fn verify_tokens_reports_a_missing_file_as_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            verify_tokens(dir.path(), EMPTY_SHA256),
            Err(SttError::Unreadable(dir.path().join(TOKENS_FILE)))
        );
    }
}
