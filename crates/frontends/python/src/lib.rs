#![allow(non_local_definitions)]
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

#[cfg(feature = "tashkeel")]
use dengjen_tashkeel::{
    create_inference_engine, do_tashkeel, DengjenTashkeelResult,
    DynamicInferenceEngine as TashkeelInferenceEngine,
};
use dengjen_tts::{
    default_batch_size, AudioOutputConfig, DengjenSpeechStreamBatched, DengjenSpeechStreamLazy,
    DengjenSpeechStreamParallel, DengjenSpeechSynthesizer, RealtimeSpeechStream,
};
use dengjen_tts_core::{
    Audio, AudioInfo, CancellationToken, DengjenError, DengjenModel, DengjenResult, SynthesisConfig,
};
use dengjen_voice_loader::load_voice;
#[cfg(feature = "tashkeel")]
use once_cell::sync::Lazy;
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(feature = "stt")]
mod stt;

#[cfg(feature = "tashkeel")]
static LIBTASHKEEL_ENGINE: Lazy<DengjenTashkeelResult<TashkeelInferenceEngine>> =
    Lazy::new(|| create_inference_engine(None));

#[cfg(feature = "tashkeel")]
fn should_diacritize(language: &str, use_tashkeel: Option<bool>) -> bool {
    if language != "ar" {
        return false;
    }
    use_tashkeel.unwrap_or(true)
}

#[cfg(not(feature = "tashkeel"))]
#[cfg_attr(not(feature = "espeak"), allow(dead_code))]
fn should_diacritize(_language: &str, _use_tashkeel: Option<bool>) -> bool {
    false
}

type PyDengjenResult<T> = Result<T, PyDengjenError>;

create_exception!(
    pydengjen,
    DengjenException,
    PyException,
    "Base Exception for all exceptions raised by pydengjen."
);

create_exception!(
    pydengjen,
    ResourceLoadError,
    DengjenException,
    "A model, config or other resource could not be loaded."
);
create_exception!(
    pydengjen,
    PhonemizationError,
    DengjenException,
    "Text could not be converted to phonemes."
);
create_exception!(
    pydengjen,
    InferenceError,
    DengjenException,
    "Model inference failed."
);
create_exception!(
    pydengjen,
    InvalidConfigurationError,
    DengjenException,
    "A voice config or an argument was invalid."
);
create_exception!(
    pydengjen,
    UnsupportedOperationError,
    DengjenException,
    "The loaded model does not support the requested operation."
);

#[derive(Debug)]
struct PyDengjenError(DengjenError);

impl From<DengjenError> for PyDengjenError {
    fn from(err: DengjenError) -> Self {
        PyDengjenError(err)
    }
}

fn exception_message(error: &DengjenError) -> String {
    format!("{error}{}", error.cause_chain())
}

impl From<PyDengjenError> for PyErr {
    fn from(py_err: PyDengjenError) -> Self {
        let message = exception_message(&py_err.0);
        match py_err.0.kind() {
            DengjenError::FailedToLoadResource(_) => ResourceLoadError::new_err(message),
            DengjenError::PhonemizationError(_) => PhonemizationError::new_err(message),
            DengjenError::InferenceError(_) => InferenceError::new_err(message),
            DengjenError::InvalidConfiguration(_) => InvalidConfigurationError::new_err(message),
            DengjenError::UnsupportedOperation(_) => UnsupportedOperationError::new_err(message),
            _ => DengjenException::new_err(message),
        }
    }
}

#[pyclass(weakref, module = "pydengjen", frozen)]
#[pyo3(name = "AudioInfo")]
struct PyWaveInfo(AudioInfo);

#[pymethods]
impl PyWaveInfo {
    #[getter]
    fn get_sample_rate(&self) -> usize {
        self.0.sample_rate
    }

    #[getter]
    fn get_num_channels(&self) -> usize {
        self.0.num_channels
    }

    #[getter]
    fn get_sample_width(&self) -> usize {
        self.0.sample_width
    }
}

impl From<AudioInfo> for PyWaveInfo {
    fn from(info: AudioInfo) -> Self {
        PyWaveInfo(info)
    }
}

#[pyclass(weakref, module = "pydengjen", frozen, from_py_object)]
#[pyo3(name = "AudioOutputConfig")]
#[derive(Clone)]
struct PyAudioOutputConfig(AudioOutputConfig);

#[pymethods]
impl PyAudioOutputConfig {
    #[new]
    #[pyo3(signature = (rate=None, volume=None, pitch=None, appended_silence_ms=None))]
    fn new(
        rate: Option<u8>,
        volume: Option<u8>,
        pitch: Option<u8>,
        appended_silence_ms: Option<u32>,
    ) -> Self {
        PyAudioOutputConfig(AudioOutputConfig {
            rate,
            volume,
            pitch,
            appended_silence_ms,
        })
    }
}

impl From<PyAudioOutputConfig> for AudioOutputConfig {
    fn from(config: PyAudioOutputConfig) -> Self {
        config.0
    }
}

#[pyclass(weakref, module = "pydengjen", frozen)]
struct WaveSamples(Audio);

#[pymethods]
impl WaveSamples {
    fn get_wave_bytes(&self, py: Python) -> Py<PyAny> {
        let wav_data = py.detach(move || self.0.as_wave_bytes());
        PyBytes::new(py, &wav_data).into()
    }

    fn save_to_file(&self, filename: &str) -> PyDengjenResult<()> {
        self.0
            .save_to_file(&PathBuf::from(filename))
            .map_err(|e| PyDengjenError::from(DengjenError::from(e)))?;
        Ok(())
    }

    #[getter]
    fn sample_rate(&self) -> usize {
        self.0.info.sample_rate
    }

    #[getter]
    fn num_channels(&self) -> usize {
        self.0.info.num_channels
    }

    #[getter]
    fn sample_width(&self) -> usize {
        self.0.info.sample_width
    }

    #[getter]
    fn inference_ms(&self) -> Option<f32> {
        self.0.inference_ms()
    }

    #[getter]
    fn duration_ms(&self) -> f32 {
        self.0.duration_ms()
    }

    #[getter]
    fn real_time_factor(&self) -> Option<f32> {
        self.0.real_time_factor()
    }
}

/// Advances `stream` with the GIL released; `Ok(None)` ends the Python iteration.
fn next_detached<I, T>(py: Python<'_>, stream: &mut I) -> PyResult<Option<T>>
where
    I: Iterator<Item = DengjenResult<T>> + Send,
    T: Send,
{
    py.detach(|| stream.next())
        .transpose()
        .map_err(|err| PyDengjenError::from(err).into())
}

#[pyclass(weakref, module = "pydengjen")]
struct LazySpeechStream(DengjenSpeechStreamLazy);

impl From<DengjenSpeechStreamLazy> for LazySpeechStream {
    fn from(stream: DengjenSpeechStreamLazy) -> Self {
        Self(stream)
    }
}

#[pymethods]
impl LazySpeechStream {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&mut self, py: Python) -> PyResult<Option<WaveSamples>> {
        Ok(next_detached(py, &mut self.0)?.map(WaveSamples))
    }
}

#[pyclass(weakref, module = "pydengjen")]
struct ParallelSpeechStream(DengjenSpeechStreamParallel);

impl From<DengjenSpeechStreamParallel> for ParallelSpeechStream {
    fn from(stream: DengjenSpeechStreamParallel) -> Self {
        Self(stream)
    }
}

#[pymethods]
impl ParallelSpeechStream {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&mut self, py: Python) -> PyResult<Option<WaveSamples>> {
        Ok(next_detached(py, &mut self.0)?.map(WaveSamples))
    }
}

#[pyclass(weakref, module = "pydengjen")]
struct BatchedSpeechStream(DengjenSpeechStreamBatched);

impl From<DengjenSpeechStreamBatched> for BatchedSpeechStream {
    fn from(stream: DengjenSpeechStreamBatched) -> Self {
        Self(stream)
    }
}

#[pymethods]
impl BatchedSpeechStream {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&mut self, py: Python) -> PyResult<Option<WaveSamples>> {
        Ok(next_detached(py, &mut self.0)?.map(WaveSamples))
    }
}

#[pyclass(weakref, module = "pydengjen")]
struct PyRealtimeSpeechStream(RealtimeSpeechStream);

#[pymethods]
impl PyRealtimeSpeechStream {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&mut self, py: Python) -> PyResult<Option<Py<PyAny>>> {
        Ok(next_detached(py, &mut self.0)?
            .map(|samples| PyBytes::new(py, &samples.as_wave_bytes()).into()))
    }
}

#[pyclass(weakref, module = "pydengjen")]
struct PiperScales {
    #[pyo3(get)]
    length_scale: f32,
    #[pyo3(get)]
    noise_scale: f32,
    #[pyo3(get)]
    noise_w: f32,
}

#[pymethods]
impl PiperScales {
    #[new]
    fn new(length_scale: f32, noise_scale: f32, noise_w: f32) -> Self {
        PiperScales {
            length_scale,
            noise_scale,
            noise_w,
        }
    }
}

#[cfg(test)]
mod value_type_tests;

#[pyclass(weakref, module = "pydengjen")]
#[pyo3(name = "PiperModel")]
struct PiperModel(Arc<dyn DengjenModel + Send + Sync>);

#[pymethods]
impl PiperModel {
    #[new]
    fn new(py: Python<'_>, config_path: &str) -> PyDengjenResult<Self> {
        let path = PathBuf::from(config_path);
        let model = py.detach(|| load_voice(&path))?;
        Ok(Self(model))
    }

    #[getter]
    fn get_speaker(&self) -> PyDengjenResult<Option<String>> {
        let Some(speaker_id) = self.current_speaker_id()? else {
            return Ok(None);
        };
        Ok(self.0.speaker_id_to_name(&speaker_id)?)
    }

    #[setter]
    fn set_speaker(&self, name: String) -> PyDengjenResult<()> {
        let Some(speaker_id) = self.0.speaker_name_to_id(&name)? else {
            return Err(PyDengjenError::from(DengjenError::OperationError(format!(
                "no speaker named '{name}'"
            ))));
        };
        let mut config = self.generic_config_or_err()?;
        config.speaker = Some(speaker_id);
        Ok(self.0.set_fallback_synthesis_config(&config)?)
    }

    fn get_scales(&self) -> PyDengjenResult<PiperScales> {
        let config = self.piper_config_or_err()?;
        Ok(PiperScales {
            length_scale: config.length_scale,
            noise_scale: config.noise_scale,
            noise_w: config.noise_w,
        })
    }

    fn set_scales(&self, length_scale: f32, noise_scale: f32, noise_w: f32) -> PyDengjenResult<()> {
        let mut config = self.generic_config_or_err()?;
        config.parameters.insert(
            dengjen_tts_piper::synth_config::LENGTH_SCALE.to_string(),
            length_scale,
        );
        config.parameters.insert(
            dengjen_tts_piper::synth_config::NOISE_SCALE.to_string(),
            noise_scale,
        );
        config.parameters.insert(
            dengjen_tts_piper::synth_config::NOISE_W.to_string(),
            noise_w,
        );
        Ok(self.0.set_fallback_synthesis_config(&config)?)
    }

    fn set_parameters(&self, parameters: HashMap<String, f32>) -> PyDengjenResult<()> {
        let mut config = self.0.get_fallback_synthesis_config()?.unwrap_or_default();
        config.parameters.extend(parameters);
        Ok(self.0.set_fallback_synthesis_config(&config)?)
    }

    fn get_parameters(&self) -> PyDengjenResult<HashMap<String, f32>> {
        Ok(self
            .0
            .get_fallback_synthesis_config()?
            .unwrap_or_default()
            .parameters)
    }
}

impl PiperModel {
    fn current_speaker_id(&self) -> PyDengjenResult<Option<i64>> {
        Ok(self
            .0
            .get_fallback_synthesis_config()?
            .and_then(|config| dengjen_tts_piper::PiperSynthesisConfig::from(&config).speaker))
    }

    fn piper_config_or_err(&self) -> PyDengjenResult<dengjen_tts_piper::PiperSynthesisConfig> {
        self.generic_config_or_err()
            .map(|config| dengjen_tts_piper::PiperSynthesisConfig::from(&config))
    }

    fn generic_config_or_err(&self) -> PyDengjenResult<SynthesisConfig> {
        self.0.get_fallback_synthesis_config()?.ok_or_else(|| {
            PyDengjenError::from(DengjenError::InvalidConfiguration(
                "this model has no Piper synthesis config to read or update".to_string(),
            ))
        })
    }
}

#[pyclass(weakref, module = "pydengjen", frozen)]
struct Dengjen(Arc<DengjenSpeechSynthesizer>);

#[pymethods]
impl Dengjen {
    #[staticmethod]
    #[pyo3(name = "with_piper")]
    fn py_with_piper(py: Python<'_>, vits_model: &PiperModel) -> PyDengjenResult<Self> {
        py.detach(|| Self::with_piper(vits_model))
    }

    #[pyo3(name = "synthesize", signature = (text, audio_output_config=None))]
    fn py_synthesize(
        &self,
        py: Python<'_>,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<LazySpeechStream> {
        py.detach(|| self.synthesize(text, audio_output_config))
    }

    #[pyo3(name = "synthesize_lazy", signature = (text, audio_output_config=None))]
    fn py_synthesize_lazy(
        &self,
        py: Python<'_>,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<LazySpeechStream> {
        py.detach(|| self.synthesize_lazy(text, audio_output_config))
    }

    #[pyo3(name = "synthesize_parallel", signature = (text, audio_output_config=None))]
    fn py_synthesize_parallel(
        &self,
        py: Python<'_>,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<ParallelSpeechStream> {
        py.detach(|| self.synthesize_parallel(text, audio_output_config))
    }

    #[pyo3(name = "synthesize_batched", signature = (text, audio_output_config=None, batch_size=None))]
    fn py_synthesize_batched(
        &self,
        py: Python<'_>,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
        batch_size: Option<usize>,
    ) -> PyDengjenResult<BatchedSpeechStream> {
        py.detach(|| self.synthesize_batched(text, audio_output_config, batch_size))
    }

    #[pyo3(name = "synthesize_streamed", signature = (text, audio_output_config=None, chunk_size=None, chunk_padding=None))]
    fn py_synthesize_streamed(
        &self,
        py: Python<'_>,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
        chunk_size: Option<usize>,
        chunk_padding: Option<usize>,
    ) -> PyDengjenResult<PyRealtimeSpeechStream> {
        py.detach(|| self.synthesize_streamed(text, audio_output_config, chunk_size, chunk_padding))
    }

    #[pyo3(name = "synthesize_to_file", signature = (filename, text, audio_output_config=None))]
    fn py_synthesize_to_file(
        &self,
        py: Python<'_>,
        filename: &str,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<()> {
        py.detach(|| self.synthesize_to_file(filename, text, audio_output_config))
    }

    #[getter]
    fn language(&self) -> PyDengjenResult<Option<String>> {
        Ok(self.0.get_language()?)
    }

    #[getter]
    fn speakers(&self) -> PyDengjenResult<Option<HashMap<i64, String>>> {
        Ok(self.0.get_speakers()?.cloned())
    }

    fn get_audio_output_info(&self) -> PyDengjenResult<PyWaveInfo> {
        Ok(self.0.audio_output_info()?.into())
    }
}

impl Dengjen {
    fn with_piper(vits_model: &PiperModel) -> PyDengjenResult<Self> {
        let model = Arc::clone(&vits_model.0);
        Ok(Self(Arc::new(DengjenSpeechSynthesizer::new(model)?)))
    }

    fn synthesize(
        &self,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<LazySpeechStream> {
        self.synthesize_lazy(text, audio_output_config)
    }

    fn synthesize_lazy(
        &self,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<LazySpeechStream> {
        let stream = self
            .0
            .synthesize_lazy(text, audio_output_config.map(|o| o.into()))?;
        Ok(stream.into())
    }

    fn synthesize_parallel(
        &self,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<ParallelSpeechStream> {
        let stream = self
            .0
            .synthesize_parallel(text, audio_output_config.map(|o| o.into()))?;
        Ok(stream.into())
    }

    fn synthesize_batched(
        &self,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
        batch_size: Option<usize>,
    ) -> PyDengjenResult<BatchedSpeechStream> {
        let batch_size = match batch_size {
            None => default_batch_size(),
            Some(n) => std::num::NonZeroUsize::new(n).ok_or_else(|| {
                PyDengjenError::from(DengjenError::InvalidConfiguration(
                    "batch_size must be greater than zero".to_string(),
                ))
            })?,
        };
        let stream =
            self.0
                .synthesize_batched(text, audio_output_config.map(|o| o.into()), batch_size)?;
        Ok(stream.into())
    }

    fn synthesize_streamed(
        &self,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
        chunk_size: Option<usize>,
        chunk_padding: Option<usize>,
    ) -> PyDengjenResult<PyRealtimeSpeechStream> {
        let stream = self.0.synthesize_streamed(
            text,
            audio_output_config.map(|o| o.into()),
            chunk_size.unwrap_or(45),
            chunk_padding.unwrap_or(3),
            CancellationToken::new(),
        )?;
        Ok(PyRealtimeSpeechStream(stream))
    }

    fn synthesize_to_file(
        &self,
        filename: &str,
        text: String,
        audio_output_config: Option<PyAudioOutputConfig>,
    ) -> PyDengjenResult<()> {
        self.0.synthesize_to_file(
            &PathBuf::from(filename),
            text,
            audio_output_config.map(|o| o.into()),
        )?;
        Ok(())
    }
}

#[cfg(feature = "tashkeel")]
fn diacritize_text(text: &str) -> PyResult<std::borrow::Cow<'_, str>> {
    let engine = LIBTASHKEEL_ENGINE
        .as_ref()
        .map_err(|err| DengjenException::new_err(err.to_string()))?;
    do_tashkeel(engine, text, None, false)
        .map(std::borrow::Cow::from)
        .map_err(|err| DengjenException::new_err(err.to_string()))
}
// should_diacritize() is always false without this feature, so this is unreachable.
#[cfg(not(feature = "tashkeel"))]
#[cfg_attr(not(feature = "espeak"), allow(dead_code))]
fn diacritize_text(_text: &str) -> PyResult<std::borrow::Cow<'_, str>> {
    unreachable!("diacritize_text called with the `tashkeel` feature disabled")
}

#[cfg(feature = "espeak")]
#[pyfunction]
#[pyo3(signature = (text, language, phoneme_separator=None, remove_lang_switch_flags=None, remove_stress=None, use_tashkeel=None))]
pub fn phonemize_text(
    py: Python<'_>,
    text: &str,
    language: &str,
    phoneme_separator: Option<char>,
    remove_lang_switch_flags: Option<bool>,
    remove_stress: Option<bool>,
    use_tashkeel: Option<bool>,
) -> PyResult<Vec<String>> {
    py.detach(|| {
        let text = if should_diacritize(language, use_tashkeel) {
            diacritize_text(text)?
        } else {
            std::borrow::Cow::from(text)
        };
        dengjen_espeak_phonemizer::text_to_phonemes(
            &text,
            language,
            phoneme_separator,
            remove_lang_switch_flags.unwrap_or(true),
            remove_stress.unwrap_or(false),
        )
        .map_err(|err| {
            PyErr::from(PyDengjenError::from(DengjenError::PhonemizationError(
                err.to_string(),
            )))
        })
    })
}

#[cfg(test)]
mod error_plumbing_tests;

#[pymodule]
fn pydengjen(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Dengjen>()?;
    m.add_class::<PiperModel>()?;
    m.add_class::<PiperScales>()?;
    m.add_class::<PyAudioOutputConfig>()?;
    m.add_class::<WaveSamples>()?;

    m.add_class::<LazySpeechStream>()?;
    m.add_class::<ParallelSpeechStream>()?;
    m.add_class::<BatchedSpeechStream>()?;
    m.add_class::<PyRealtimeSpeechStream>()?;

    m.add("DengjenException", m.py().get_type::<DengjenException>())?;
    m.add("ResourceLoadError", m.py().get_type::<ResourceLoadError>())?;
    m.add(
        "PhonemizationError",
        m.py().get_type::<PhonemizationError>(),
    )?;
    m.add("InferenceError", m.py().get_type::<InferenceError>())?;
    m.add(
        "InvalidConfigurationError",
        m.py().get_type::<InvalidConfigurationError>(),
    )?;
    m.add(
        "UnsupportedOperationError",
        m.py().get_type::<UnsupportedOperationError>(),
    )?;

    #[cfg(feature = "espeak")]
    m.add_function(wrap_pyfunction!(phonemize_text, m)?)?;

    #[cfg(feature = "stt")]
    {
        m.add_class::<stt::Recognizer>()?;
        m.add("SttError", m.py().get_type::<stt::SttError>())?;
    }

    Ok(())
}

#[cfg(test)]
mod model_and_synthesizer_tests;
