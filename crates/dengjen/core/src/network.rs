//! Loading of a voice's network file.

use crate::external_data::has_external_data;
use dengjen_core::{ConfinedFolder, ConfinedReadError, RuntimeSetupError};
use ort::session::{builder::SessionBuilder, Session};
use std::error::Error;
use std::fmt;
use std::path::Path;

const EXTERNAL_WEIGHTS_FOLDER: &str = "session.model_external_initializers_file_folder_path";
const NO_EXTERNAL_WEIGHTS: &str = "dengjen-loads-no-external-weights";
const MAX_FILE_NAME_LEN: usize = 255;
const ORT_FORMAT_IDENTIFIER: &[u8] = b"ORTM";
const ORT_FORMAT_IDENTIFIER_OFFSET: usize = 4;

/// Why [`load_network`] returned no session.
#[derive(Debug)]
#[non_exhaustive]
pub enum NetworkLoadError {
    /// ONNX Runtime could not be set up.
    Runtime(RuntimeSetupError),
    /// The file is outside the folder, or cannot be read.
    Read(ConfinedReadError),
    /// The network keeps its weights in a separate file.
    SeparateWeights,
    /// The network is in the ORT format of ONNX Runtime, not in the ONNX format.
    OrtFormat,
    /// ONNX Runtime refused the network.
    Session(ort::Error),
}

impl fmt::Display for NetworkLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(cause) => cause.fmt(f),
            Self::Read(cause) => cause.fmt(f),
            Self::SeparateWeights => f.write_str(
                "the network keeps its weights in a separate file, which is not supported; export it as one file",
            ),
            Self::OrtFormat => f.write_str(
                "the network is in the ORT format, which is not supported; export it as an ONNX file",
            ),
            Self::Session(cause) => cause.fmt(f),
        }
    }
}

impl Error for NetworkLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Runtime(cause) => Some(cause),
            Self::Read(cause) => Some(cause),
            Self::SeparateWeights | Self::OrtFormat => None,
            Self::Session(cause) => Some(cause),
        }
    }
}

/// Loads the network at `relative` inside `folder`.
///
/// [`dengjen_core::read_within`] reads the file, so the network never comes from outside `folder`
/// under the conditions stated there. A network that keeps weights in a separate file is refused,
/// wherever those weights lie, and ONNX Runtime does not receive it. A network in the ORT format is
/// refused as well, because this function cannot check it for separate weights. Only a damaged
/// network can pass these checks, and ONNX Runtime then finds no weights outside the file.
///
/// # Errors
///
/// See [`NetworkLoadError`].
pub fn load_network(folder: &Path, relative: &str) -> Result<Session, NetworkLoadError> {
    load_network_in(&ConfinedFolder::new(folder), relative)
}

/// [`load_network`] for a folder that someone else can replace: [`ConfinedFolder::read`] reads
/// the file.
///
/// # Errors
///
/// See [`NetworkLoadError`].
pub fn load_network_in(
    folder: &ConfinedFolder,
    relative: &str,
) -> Result<Session, NetworkLoadError> {
    let mut builder = network_builder()?;
    let network = folder.read(relative).map_err(NetworkLoadError::Read)?;
    if is_ort_format(&network) {
        return Err(NetworkLoadError::OrtFormat);
    }
    if has_external_data(&network) {
        return Err(NetworkLoadError::SeparateWeights);
    }
    builder
        .commit_from_memory(&network)
        .map_err(NetworkLoadError::Session)
}

fn is_ort_format(network: &[u8]) -> bool {
    network
        .get(ORT_FORMAT_IDENTIFIER_OFFSET..)
        .is_some_and(|rest| rest.starts_with(ORT_FORMAT_IDENTIFIER))
}

fn network_builder() -> Result<SessionBuilder, NetworkLoadError> {
    let builder = dengjen_core::session_builder().map_err(NetworkLoadError::Runtime)?;
    without_external_weights(builder)
        .map_err(|cause| NetworkLoadError::Runtime(RuntimeSetupError::Session(cause)))
}

fn without_external_weights(builder: SessionBuilder) -> Result<SessionBuilder, ort::Error> {
    Ok(builder.with_config_entry(EXTERNAL_WEIGHTS_FOLDER, impossible_folder())?)
}

/// A folder that cannot exist, because its name is longer than file systems allow.
///
/// Without such a folder, ONNX Runtime looks for separate weights in the working directory.
fn impossible_folder() -> String {
    format!("{NO_EXTERNAL_WEIGHTS}{}", "-".repeat(MAX_FILE_NAME_LEN))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onnx_runtime_looks_for_separate_weights_only_in_the_impossible_folder() {
        let network = include_bytes!("../tests/fixtures/external_data.onnx");
        let error = network_builder()
            .unwrap()
            .commit_from_memory(network)
            .unwrap_err();
        assert!(error.to_string().contains(NO_EXTERNAL_WEIGHTS), "{error}");
    }
}
