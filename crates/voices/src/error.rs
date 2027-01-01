//! The errors every public call returns.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError {
    Network(String),
    CatalogueParse(String),
    /// The address served a signed catalogue with a lower version than the cached one.
    OlderCatalogue(String),
    NoCatalogue,
    UnknownVoice(String),
    InvalidKey(String),
    UnsafePath(String),
    DigestMismatch(PathBuf),
    SizeMismatch(PathBuf),
    Cancelled,
    Busy(String),
    NotInstalled(String),
    /// The catalogue names a phoneme type that Dengjen cannot produce for this voice.
    UnsupportedPhonemeType {
        key: String,
        phoneme_type: String,
    },
    Io(PathBuf, io::ErrorKind),
}

pub type VoiceResult<T> = Result<T, VoiceError>;

impl VoiceError {
    pub(crate) fn io(path: &Path, error: &io::Error) -> Self {
        Self::Io(path.to_path_buf(), error.kind())
    }
}

pub(crate) fn io_at(path: &Path) -> impl Fn(io::Error) -> VoiceError + '_ {
    move |error| VoiceError::io(path, &error)
}

pub(crate) fn not_found(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
}

pub(crate) fn not_cancelled(cancelled: &dyn Fn() -> bool) -> VoiceResult<()> {
    if cancelled() {
        Err(VoiceError::Cancelled)
    } else {
        Ok(())
    }
}

impl fmt::Display for VoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(reason) => write!(f, "network error: {reason}"),
            Self::CatalogueParse(reason) => write!(f, "invalid catalogue: {reason}"),
            Self::OlderCatalogue(url) => {
                write!(f, "{url} is older than the catalogue already downloaded")
            }
            Self::NoCatalogue => f.write_str("no catalogue loaded"),
            Self::UnknownVoice(key) => write!(f, "unknown voice: {key}"),
            Self::InvalidKey(key) => write!(f, "invalid voice key: {key}"),
            Self::UnsafePath(path) => write!(f, "unsafe file path in catalogue: {path}"),
            Self::DigestMismatch(path) => write!(f, "digest mismatch for {}", path.display()),
            Self::SizeMismatch(path) => write!(f, "size mismatch for {}", path.display()),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Busy(key) => write!(f, "voice {key} is being changed by another call"),
            Self::NotInstalled(key) => write!(f, "voice not installed: {key}"),
            Self::UnsupportedPhonemeType { key, phoneme_type } => write!(
                f,
                "voice {key} needs the phoneme type `{phoneme_type}`, which Dengjen does not support"
            ),
            Self::Io(path, kind) => write!(f, "{kind} on {}", path.display()),
        }
    }
}

impl std::error::Error for VoiceError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_names_its_subject() {
        let path = PathBuf::from("/v/a.onnx");
        let cases = [
            (VoiceError::Network("x".into()), "network error: x"),
            (
                VoiceError::CatalogueParse("x".into()),
                "invalid catalogue: x",
            ),
            (
                VoiceError::OlderCatalogue("https://x.test/v".into()),
                "https://x.test/v is older than the catalogue already downloaded",
            ),
            (VoiceError::NoCatalogue, "no catalogue loaded"),
            (VoiceError::UnknownVoice("ku".into()), "unknown voice: ku"),
            (VoiceError::InvalidKey("..".into()), "invalid voice key: .."),
            (
                VoiceError::UnsafePath("../x".into()),
                "unsafe file path in catalogue: ../x",
            ),
            (
                VoiceError::DigestMismatch(path.clone()),
                "digest mismatch for /v/a.onnx",
            ),
            (
                VoiceError::SizeMismatch(path.clone()),
                "size mismatch for /v/a.onnx",
            ),
            (VoiceError::Cancelled, "cancelled"),
            (
                VoiceError::Busy("ku".into()),
                "voice ku is being changed by another call",
            ),
            (
                VoiceError::NotInstalled("ku".into()),
                "voice not installed: ku",
            ),
            (
                VoiceError::UnsupportedPhonemeType {
                    key: "st".into(),
                    phoneme_type: "rules".into(),
                },
                "voice st needs the phoneme type `rules`, which Dengjen does not support",
            ),
            (
                VoiceError::Io(path, io::ErrorKind::NotFound),
                "entity not found on /v/a.onnx",
            ),
        ];
        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn io_errors_keep_the_path_and_kind() {
        let error = io::Error::from(io::ErrorKind::NotFound);
        assert_eq!(
            VoiceError::io(Path::new("/x"), &error),
            VoiceError::Io(PathBuf::from("/x"), io::ErrorKind::NotFound)
        );
    }
}
