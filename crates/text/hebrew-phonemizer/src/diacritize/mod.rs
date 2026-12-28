//! Predicts Hebrew points with a Nakdimon ONNX model.

mod alphabet;
mod merge;
mod output;
mod restore;

pub use output::num_classes;
pub(crate) use restore::restore;

use crate::script::is_point;
use dengjen_tts_core::{load_network_in, ConfinedFolder, DengjenError, DengjenResult};
use merge::Predictions;
use ndarray::Array2;
use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use std::path::Path;
use std::sync::Mutex;

/// A loaded Nakdimon model. Calls from several threads run one at a time.
pub struct NakdimonEngine(Mutex<Session>);

/// Loads the model at `model_path`.
///
/// # Errors
///
/// [`DengjenError::InferenceError`] when the session cannot be created, or when
/// [`dengjen_tts_core::load_network`] refuses the file within its own folder.
pub fn create_nakdimon_engine(model_path: &Path) -> DengjenResult<NakdimonEngine> {
    let (folder, name) = folder_and_name(model_path)
        .ok_or_else(|| session_error("the model path does not end in a UTF-8 file name"))?;
    create_nakdimon_engine_in(&ConfinedFolder::new(folder), name)
}

/// [`create_nakdimon_engine`] for a folder that someone else can replace: the model `name` is
/// read through `folder`, which refuses links out of its folders.
///
/// # Errors
///
/// Returns the same errors as [`create_nakdimon_engine`].
pub fn create_nakdimon_engine_in(
    folder: &ConfinedFolder,
    name: &str,
) -> DengjenResult<NakdimonEngine> {
    let session = load_network_in(folder, name).map_err(session_error)?;
    Ok(NakdimonEngine(Mutex::new(session)))
}

fn folder_and_name(path: &Path) -> Option<(&Path, &str)> {
    Some((path.parent()?, path.file_name()?.to_str()?))
}

fn session_error(cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::InferenceError(format!(
        "Failed to initialize the Nakdimon inference session: {cause}"
    ))
}

fn inference_error(cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::InferenceError(format!("Nakdimon inference failed: {cause}"))
}

impl NakdimonEngine {
    /// Replaces every point in `text` with the model's prediction.
    ///
    /// # Errors
    ///
    /// [`DengjenError::InferenceError`] when the model fails or its output is malformed.
    pub fn diacritize(&self, text: &str) -> DengjenResult<String> {
        let letters: Vec<char> = text.chars().filter(|&c| !is_point(c)).collect();
        if letters.is_empty() {
            return Ok(String::new());
        }
        let predictions = self.predict(&letters)?;
        Ok(merge::merge(&letters, &predictions))
    }

    fn predict(&self, letters: &[char]) -> DengjenResult<Predictions> {
        let ids = letters.iter().map(|&c| alphabet::input_id(c) as f32);
        let input =
            Array2::from_shape_vec((1, letters.len()), ids.collect()).map_err(inference_error)?;
        let input = Tensor::from_array(input).map_err(inference_error)?;
        let mut session = self.0.lock().map_err(inference_error)?;
        let outputs = session.run(ort::inputs![input]).map_err(inference_error)?;
        read_heads(&outputs, letters.len())
    }
}

fn read_heads(outputs: &SessionOutputs<'_>, seq_len: usize) -> DengjenResult<Predictions> {
    let mut heads = outputs.values();
    let (Some(niqqud), Some(dagesh), Some(sin)) = (heads.next(), heads.next(), heads.next()) else {
        return Err(inference_error(format!(
            "expected 3 output tensors (niqqud, dagesh, sin), model produced {}",
            outputs.len()
        )));
    };
    Ok(Predictions {
        niqqud: output::best_classes(&niqqud, seq_len, alphabet::NIQQUD.len())?,
        dagesh: output::best_classes(&dagesh, seq_len, alphabet::DAGESHES.len())?,
        sin: output::best_classes(&sin, seq_len, alphabet::SIN_DOTS.len())?,
    })
}
