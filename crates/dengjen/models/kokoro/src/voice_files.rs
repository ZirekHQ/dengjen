//! Reading of the files of a voice, each confined to a folder.

use dengjen_core::ConfinedReadError;
use dengjen_tts_core::{load_network, DengjenError, DengjenResult, NetworkLoadError};
use ort::session::Session;
use std::fmt::Display;
use std::path::{Path, PathBuf};

const NETWORK_FAILURE: &str = "Failed to load Kokoro ONNX model at";

/// The folder that a voice file must not leave.
#[derive(Clone, Copy)]
pub(crate) enum Confinement<'a> {
    VoiceFolder(&'a Path),
    /// The folder that holds the file itself.
    OwnFolder,
}

impl<'a> Confinement<'a> {
    pub(crate) fn file(self, path: PathBuf) -> VoiceFile<'a> {
        VoiceFile {
            confinement: self,
            path,
        }
    }
}

pub(crate) struct VoiceFile<'a> {
    confinement: Confinement<'a>,
    path: PathBuf,
}

impl VoiceFile<'_> {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the whole file. `failure` starts the message of a read error, before the path.
    pub(crate) fn read(&self, failure: &str) -> DengjenResult<Vec<u8>> {
        let (folder, relative) = self.location(failure)?;
        dengjen_core::read_within(folder, relative).map_err(|cause| self.read_error(failure, cause))
    }

    pub(crate) fn load_network(&self) -> DengjenResult<Session> {
        let (folder, relative) = self.location(NETWORK_FAILURE)?;
        load_network(folder, relative).map_err(|cause| self.network_error(cause))
    }

    fn location(&self, failure: &str) -> DengjenResult<(&Path, &str)> {
        let folder = self.folder();
        let relative = self.path.strip_prefix(folder).unwrap_or(&self.path);
        if relative.file_name().is_none() {
            return Err(self.failed(failure, "the path does not name a file"));
        }
        let relative = relative.to_str().ok_or_else(|| self.not_utf8())?;
        Ok((folder, relative))
    }

    fn folder(&self) -> &Path {
        match self.confinement {
            Confinement::VoiceFolder(folder) => folder,
            Confinement::OwnFolder => self.path.parent().unwrap_or(Path::new("")),
        }
    }

    fn network_error(&self, cause: NetworkLoadError) -> DengjenError {
        match cause {
            NetworkLoadError::Runtime(cause) => {
                DengjenError::FailedToLoadResource(cause.to_string())
            }
            NetworkLoadError::Read(cause) => self.read_error(NETWORK_FAILURE, cause),
            other => self.failed(NETWORK_FAILURE, other),
        }
    }

    fn read_error(&self, failure: &str, cause: ConfinedReadError) -> DengjenError {
        match cause {
            ConfinedReadError::Escapes(_) => self.escape(),
            ConfinedReadError::Io { source, .. } => self.failed(failure, source),
            other => self.failed(failure, other),
        }
    }

    fn failed(&self, failure: &str, cause: impl Display) -> DengjenError {
        DengjenError::FailedToLoadResource(format!("{failure} `{}`: {cause}", self.path.display()))
    }

    fn escape(&self) -> DengjenError {
        DengjenError::InvalidConfiguration(format!(
            "`{}` must be a file inside the voice directory, also after following symlinks",
            self.path.display()
        ))
    }

    fn not_utf8(&self) -> DengjenError {
        DengjenError::InvalidConfiguration(format!(
            "the file name of `{}` is not valid UTF-8",
            self.path.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILURE: &str = "Failed to read";

    fn read_error(confinement: Confinement<'_>, path: &Path) -> DengjenError {
        confinement
            .file(path.to_path_buf())
            .read(FAILURE)
            .unwrap_err()
    }

    #[test]
    fn a_path_without_a_file_name_is_a_load_error() {
        for path in ["/", "voice/..", ""] {
            let error = read_error(Confinement::OwnFolder, Path::new(path));
            let message = format!("Failed to read `{path}`: the path does not name a file");
            assert!(
                matches!(&error, DengjenError::FailedToLoadResource(text) if *text == message),
                "{error:?}"
            );
        }
    }

    #[test]
    fn the_voice_folder_itself_is_a_load_error() {
        let voice = tempfile::tempdir().unwrap();
        let error = read_error(
            Confinement::VoiceFolder(voice.path()),
            &voice.path().join("."),
        );
        assert!(
            matches!(&error, DengjenError::FailedToLoadResource(text) if text.ends_with("the path does not name a file")),
            "{error:?}"
        );
    }

    #[test]
    fn a_file_outside_the_voice_folder_is_an_invalid_configuration() {
        let (voice, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let path = outside.path().join("tokenizer.json");
        std::fs::write(&path, "{}").unwrap();
        let error = read_error(Confinement::VoiceFolder(voice.path()), &path);
        assert!(
            matches!(error.kind(), DengjenError::InvalidConfiguration(_)),
            "{error:?}"
        );
        assert_eq!(
            Confinement::OwnFolder.file(path).read(FAILURE).unwrap(),
            b"{}"
        );
    }

    #[test]
    fn a_damaged_network_is_a_plain_load_error() {
        let voice = tempfile::tempdir().unwrap();
        let path = voice.path().join("model.onnx");
        std::fs::write(&path, "damaged").unwrap();
        let error = Confinement::VoiceFolder(voice.path())
            .file(path)
            .load_network()
            .unwrap_err();
        assert!(
            matches!(&error, DengjenError::FailedToLoadResource(text) if text.starts_with(NETWORK_FAILURE)),
            "{error:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_its_own_folder_is_an_invalid_configuration() {
        let (own, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (target, link) = (outside.path().join("target"), own.path().join("link"));
        std::fs::write(&target, "x").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let error = read_error(Confinement::OwnFolder, &link);
        assert!(
            matches!(error.kind(), DengjenError::InvalidConfiguration(_)),
            "{error:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_name_that_is_not_utf8_is_an_invalid_configuration() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let path = Path::new(OsStr::from_bytes(b"voice-\xff.onnx"));
        let error = read_error(Confinement::OwnFolder, path);
        assert!(
            matches!(&error, DengjenError::InvalidConfiguration(text) if text.contains("UTF-8")),
            "{error:?}"
        );
    }
}
