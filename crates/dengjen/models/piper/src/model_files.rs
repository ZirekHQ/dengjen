//! Loading of a voice's network files.
//!
//! [`load_network_in`] reads and checks each file. It states which links and weights it refuses.

use dengjen_core::ConfinedReadError;
use dengjen_tts_core::{
    load_network_in, ConfinedFolder, DengjenError, DengjenResult, NetworkLoadError,
};
use ort::session::Session;
use std::fmt::Display;
use std::path::Path;

/// Loads the network at `path`, which must be a regular file inside its own folder, also after
/// following symlinks.
///
/// # Errors
///
/// - [`DengjenError::InvalidConfiguration`] if the file is a link that leaves the folder, or its
///   name is not UTF-8.
/// - [`DengjenError::InferenceError`] if the file cannot be read, is not a network in the ONNX
///   format, or keeps its weights in a separate file.
pub(crate) fn load_session(path: &Path) -> DengjenResult<Session> {
    load_session_in(&ConfinedFolder::containing(path), path)
}

/// [`load_session`] for the file that `path` names in `folder`, read through that folder.
pub(crate) fn load_session_in(folder: &ConfinedFolder, path: &Path) -> DengjenResult<Session> {
    let Some(name) = path.file_name() else {
        let cause = format!("`{}` does not name a file", path.display());
        return Err(init_error(&cause));
    };
    let Some(name) = name.to_str() else {
        return Err(DengjenError::InvalidConfiguration(format!(
            "the file name of `{}` is not valid UTF-8",
            path.display()
        )));
    };
    load_network_in(folder, name).map_err(|cause| load_error(path, cause))
}

fn load_error(path: &Path, cause: NetworkLoadError) -> DengjenError {
    match cause {
        NetworkLoadError::Read(cause @ ConfinedReadError::Escapes(_)) => {
            DengjenError::InvalidConfiguration(format!(
                "`{}` must be a file inside the voice directory, also after following symlinks",
                path.display()
            ))
            .with_source(cause)
        }
        NetworkLoadError::SeparateWeights => DengjenError::InferenceError(format!(
            "`{}` keeps its weights in a separate file, which is not supported; export the network as one file",
            path.display()
        ))
        .with_source(NetworkLoadError::SeparateWeights),
        NetworkLoadError::Runtime(cause) => init_error(&cause),
        NetworkLoadError::Read(cause) => init_error(&cause),
        cause => init_error(&format!(
            "Load model from {} failed:{cause}",
            path.display()
        )),
    }
}

fn init_error(cause: &dyn Display) -> DengjenError {
    DengjenError::InferenceError(format!(
        "Failed to initialize onnxruntime inference session: `{cause}`"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_network_error_names_the_file() {
        let folder = tempfile::tempdir().unwrap();
        for content in ["", "not a model"] {
            let path = folder.path().join("decoder.onnx");
            std::fs::write(&path, content).unwrap();
            let error = load_session(&path).err();
            assert!(
                matches!(&error, Some(DengjenError::InferenceError(message)) if message.contains(&path.display().to_string())),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_path_without_a_file_name_is_an_inference_error() {
        let error = load_session(Path::new("/")).err();
        assert!(
            matches!(&error, Some(DengjenError::InferenceError(message)) if message.contains("does not name a file")),
            "{error:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_name_that_is_not_utf8_is_an_invalid_configuration() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let error = load_session(Path::new(OsStr::from_bytes(b"voice-\xff.onnx"))).err();
        assert!(
            matches!(&error, Some(DengjenError::InvalidConfiguration(message)) if message.contains("UTF-8")),
            "{error:?}"
        );
    }
}
