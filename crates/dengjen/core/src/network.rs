//! Loading of a voice's network file.

use crate::external_data::has_external_data;
use dengjen_core::{ConfinedReadError, RuntimeSetupError};
use ort::session::{builder::SessionBuilder, Session};
use std::error::Error;
use std::fmt;
use std::path::Path;

const EXTERNAL_WEIGHTS_FOLDER: &str = "session.model_external_initializers_file_folder_path";
const NO_EXTERNAL_WEIGHTS: &str = "dengjen-loads-no-external-weights";
const MAX_FILE_NAME_LEN: usize = 255;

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
            Self::Session(cause) => cause.fmt(f),
        }
    }
}

impl Error for NetworkLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Runtime(cause) => Some(cause),
            Self::Read(cause) => Some(cause),
            Self::SeparateWeights => None,
            Self::Session(cause) => Some(cause),
        }
    }
}

/// Loads the network at `relative` inside `folder`.
///
/// [`dengjen_core::read_within`] reads the file, so the network never comes from outside `folder`
/// under the conditions stated there. A network that keeps weights in a separate file is refused,
/// wherever those weights lie, and ONNX Runtime does not receive it. Only a damaged network can pass
/// this check, and ONNX Runtime then finds no weights outside the file.
///
/// # Errors
///
/// See [`NetworkLoadError`].
pub fn load_network(folder: &Path, relative: &str) -> Result<Session, NetworkLoadError> {
    let builder = dengjen_core::session_builder().map_err(NetworkLoadError::Runtime)?;
    let mut builder = without_external_weights(builder)
        .map_err(|cause| NetworkLoadError::Runtime(RuntimeSetupError::Session(cause)))?;
    let network = dengjen_core::read_within(folder, relative).map_err(NetworkLoadError::Read)?;
    if has_external_data(&network) {
        return Err(NetworkLoadError::SeparateWeights);
    }
    builder
        .commit_from_memory(&network)
        .map_err(NetworkLoadError::Session)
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
        let mut builder =
            without_external_weights(dengjen_core::session_builder().unwrap()).unwrap();
        let error = builder.commit_from_memory(network).unwrap_err();
        assert!(error.to_string().contains(NO_EXTERNAL_WEIGHTS), "{error}");
    }
}
