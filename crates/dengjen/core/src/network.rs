//! Loading of a voice's network file.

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
    SeparateWeights(ort::Error),
    /// ONNX Runtime refused the network.
    Session(ort::Error),
}

impl fmt::Display for NetworkLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(cause) => cause.fmt(f),
            Self::Read(cause) => cause.fmt(f),
            Self::SeparateWeights(_) => f.write_str(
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
            Self::SeparateWeights(cause) | Self::Session(cause) => Some(cause),
        }
    }
}

/// Loads the network at `relative` inside `folder`, on [`dengjen_core::session_builder`].
///
/// [`dengjen_core::read_within`] reads the file, so the network never comes from outside `folder`
/// under the conditions stated there. ONNX Runtime receives the bytes and opens no file itself.
///
/// # Errors
///
/// See [`NetworkLoadError`].
pub fn load_network(folder: &Path, relative: &str) -> Result<Session, NetworkLoadError> {
    let builder = dengjen_core::session_builder().map_err(NetworkLoadError::Runtime)?;
    let mut builder = without_external_weights(builder).map_err(NetworkLoadError::Session)?;
    let network = dengjen_core::read_within(folder, relative).map_err(NetworkLoadError::Read)?;
    builder.commit_from_memory(&network).map_err(refusal)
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

fn refusal(cause: ort::Error) -> NetworkLoadError {
    if cause.to_string().contains(NO_EXTERNAL_WEIGHTS) {
        NetworkLoadError::SeparateWeights(cause)
    } else {
        NetworkLoadError::Session(cause)
    }
}
