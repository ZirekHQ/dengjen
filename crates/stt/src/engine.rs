use crate::{SttError, MODEL_FILE, TOKENS_FILE};
use sherpa_onnx::{
    OfflineModelConfig, OfflineOmnilingualAsrCtcModelConfig, OfflineRecognizer,
    OfflineRecognizerConfig,
};
use std::path::Path;

const MODEL_RATE: i64 = 16_000;
// sherpa-onnx#4042: shorter streams abort the process instead of returning an error.
const MIN_MODEL_SAMPLES: i64 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecognizerConfig {
    pub num_threads: i32,
}

impl Default for RecognizerConfig {
    fn default() -> Self {
        Self { num_threads: 2 }
    }
}

/// Offline recognizer over an omnilingual CTC model directory holding
/// [`MODEL_FILE`] and [`TOKENS_FILE`].
///
/// Loading a corrupt model file aborts the process; call [`crate::verify_model`] first.
pub struct Recognizer(OfflineRecognizer);

fn require_file(dir: &Path, name: &str) -> Result<String, SttError> {
    let path = dir.join(name);
    path.is_file()
        .then(|| path.to_string_lossy().into_owned())
        .ok_or(SttError::MissingModelFile(path))
}

fn validate(samples: &[f32], sample_rate: i32) -> Result<(), SttError> {
    validate_len(samples.len(), sample_rate)
}

fn validate_len(len: usize, sample_rate: i32) -> Result<(), SttError> {
    let len = i32::try_from(len).map_err(|_| SttError::InvalidAudio("too many samples"))?;
    if len == 0 {
        return Err(SttError::InvalidAudio("no samples"));
    }
    if sample_rate <= 0 {
        return Err(SttError::InvalidAudio("sample rate must be positive"));
    }
    if i64::from(len) * MODEL_RATE / i64::from(sample_rate) < MIN_MODEL_SAMPLES {
        return Err(SttError::InvalidAudio("shorter than 25 ms"));
    }
    Ok(())
}

impl Recognizer {
    pub fn new(model_dir: &Path, config: RecognizerConfig) -> Result<Self, SttError> {
        let model = require_file(model_dir, MODEL_FILE)?;
        let tokens = require_file(model_dir, TOKENS_FILE)?;
        let config = OfflineRecognizerConfig {
            model_config: OfflineModelConfig {
                omnilingual: OfflineOmnilingualAsrCtcModelConfig { model: Some(model) },
                tokens: Some(tokens),
                num_threads: config.num_threads,
                ..Default::default()
            },
            ..Default::default()
        };
        OfflineRecognizer::create(&config)
            .map(Self)
            .ok_or_else(|| SttError::ModelLoad(model_dir.to_path_buf()))
    }

    /// Transcribes mono `samples` recorded at `sample_rate` Hz; the engine resamples
    /// to the model's rate.
    pub fn recognize(&self, samples: &[f32], sample_rate: i32) -> Result<String, SttError> {
        validate(samples, sample_rate)?;
        let stream = self.0.create_stream();
        stream.accept_waveform(sample_rate, samples);
        self.0.decode(&stream);
        stream.get_result().map(|r| r.text).ok_or(SttError::Decode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_model_file_names_the_expected_path() {
        let dir = tempfile::tempdir().unwrap();
        let error = Recognizer::new(dir.path(), RecognizerConfig::default()).err();
        assert_eq!(
            error,
            Some(SttError::MissingModelFile(dir.path().join(MODEL_FILE)))
        );
    }

    #[test]
    fn missing_tokens_file_is_reported_after_the_model_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MODEL_FILE), b"").unwrap();
        let error = Recognizer::new(dir.path(), RecognizerConfig::default()).err();
        assert_eq!(
            error,
            Some(SttError::MissingModelFile(dir.path().join(TOKENS_FILE)))
        );
    }

    #[test]
    fn empty_samples_and_bad_rates_are_invalid_audio() {
        assert_eq!(
            validate(&[], 16_000),
            Err(SttError::InvalidAudio("no samples"))
        );
        assert!(validate(&[0.0], 0).is_err());
    }

    #[test]
    fn sample_counts_beyond_the_native_i32_limit_are_rejected() {
        let limit = usize::try_from(i32::MAX).unwrap();
        assert_eq!(validate_len(limit, 16_000), Ok(()));
        assert_eq!(
            validate_len(limit + 1, 16_000),
            Err(SttError::InvalidAudio("too many samples"))
        );
    }

    #[test]
    fn audio_under_25_ms_is_rejected_at_any_rate() {
        let short = SttError::InvalidAudio("shorter than 25 ms");
        assert_eq!(validate(&[0.0; 399], 16_000), Err(short));
        assert_eq!(validate(&[0.0; 400], 16_000), Ok(()));
        assert!(validate(&[0.0; 1_000], 48_000).is_err());
        assert_eq!(validate(&[0.0; 1_200], 48_000), Ok(()));
    }
}
