//! The MeloTTS network: its confined load and one synthesis run.

use crate::phone_sequence::PhoneSequence;
use crate::synth_config::MeloSynthesisConfig;
use dengjen_core::ConfinedReadError;
use dengjen_tts_core::{
    load_network_in, lock_ignoring_poison, ConfinedFolder, DengjenError, DengjenResult,
    NetworkLoadError,
};
use ort::session::{Session, SessionOutputs};
use ort::value::{PrimitiveTensorElementType, Tensor};
use std::fmt::{Debug, Display};
use std::path::Path;
use std::sync::Mutex;

const AUDIO_OUTPUT: &str = "y";
const UNSET_SPEAKER: i64 = 0;

pub(crate) struct MeloNetwork {
    session: Mutex<Session>,
}

impl MeloNetwork {
    /// Loads the network at `path`, which must be inside `folder`.
    pub(crate) fn load(folder: &ConfinedFolder, path: &Path) -> DengjenResult<Self> {
        let relative = path.strip_prefix(folder.path()).unwrap_or(path);
        if relative.as_os_str().is_empty() {
            return Err(load_failure(path, "the path does not name a file"));
        }
        let session = load_network_in(folder, &relative.to_string_lossy())
            .map_err(|cause| load_error(path, cause))?;
        Ok(Self {
            session: Mutex::new(session),
        })
    }

    pub(crate) fn synthesize(
        &self,
        sequence: PhoneSequence,
        settings: &MeloSynthesisConfig,
    ) -> DengjenResult<Vec<f32>> {
        let length = sequence.phones.len();
        let inputs = ort::inputs![
            "x" => tensor([1, length], sequence.phones)?,
            "x_lengths" => scalar(length as i64)?,
            "tones" => tensor([1, length], sequence.tones)?,
            "sid" => scalar(settings.speaker.unwrap_or(UNSET_SPEAKER))?,
            "noise_scale" => scalar(settings.noise_scale)?,
            "length_scale" => scalar(settings.length_scale)?,
            "noise_scale_w" => scalar(settings.noise_scale_w)?,
        ];
        let mut session = lock_ignoring_poison(&self.session);
        let outputs = session
            .run(inputs)
            .map_err(|cause| inference_error(format!("MeloTTS inference failed: {cause}")))?;
        audio_samples(&outputs)
    }
}

fn load_error(path: &Path, cause: NetworkLoadError) -> DengjenError {
    match cause {
        NetworkLoadError::Runtime(cause) => DengjenError::FailedToLoadResource(cause.to_string()),
        NetworkLoadError::Read(ConfinedReadError::Escapes(_)) => {
            DengjenError::InvalidConfiguration(format!(
                "`{}` must be a file inside the voice directory, also after following symlinks",
                path.display()
            ))
        }
        NetworkLoadError::Read(ConfinedReadError::Io { source, .. }) => load_failure(path, source),
        other => load_failure(path, other),
    }
}

fn load_failure(path: &Path, cause: impl Display) -> DengjenError {
    DengjenError::FailedToLoadResource(format!(
        "Failed to load MeloTTS ONNX model at `{}`: {cause}",
        path.display()
    ))
}

fn scalar<T>(value: T) -> DengjenResult<Tensor<T>>
where
    T: PrimitiveTensorElementType + Debug + Clone + 'static,
{
    tensor([1], vec![value])
}

fn tensor<T, const N: usize>(shape: [usize; N], values: Vec<T>) -> DengjenResult<Tensor<T>>
where
    T: PrimitiveTensorElementType + Debug + Clone + 'static,
{
    Tensor::from_array((shape, values))
        .map_err(|cause| DengjenError::with_message(cause.to_string()))
}

fn audio_samples(outputs: &SessionOutputs<'_>) -> DengjenResult<Vec<f32>> {
    let audio = outputs.get(AUDIO_OUTPUT).ok_or_else(|| {
        inference_error(format!(
            "MeloTTS model has no output named `{AUDIO_OUTPUT}`"
        ))
    })?;
    let (_, samples) = audio
        .try_extract_tensor::<f32>()
        .map_err(|cause| inference_error(format!("Failed to extract MeloTTS output: {cause}")))?;
    Ok(samples.to_vec())
}

fn inference_error(message: String) -> DengjenError {
    DengjenError::InferenceError(message)
}
