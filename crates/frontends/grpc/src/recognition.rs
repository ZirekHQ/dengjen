//! Speech recognition behind the `Recognize` RPC: PCM decoding, the recognizer seam and its
//! configuration.

use std::path::PathBuf;
use std::sync::Arc;

pub const MODEL_DIR_VAR: &str = "DENGJEN_GRPC_STT_MODEL_DIR";
pub const MODEL_SHA256_VAR: &str = "DENGJEN_GRPC_STT_MODEL_SHA256";
pub const TOKENS_SHA256_VAR: &str = "DENGJEN_GRPC_STT_TOKENS_SHA256";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecognitionError {
    InvalidAudio(String),
    Failed,
}

pub trait Transcriber: Send + Sync {
    fn transcribe(&self, samples: &[f32], sample_rate: i32) -> Result<String, RecognitionError>;
}

/// Decodes little-endian 16-bit PCM into samples in `[-1.0, 1.0)`.
pub fn pcm_s16le_to_f32(pcm: &[u8]) -> Result<Vec<f32>, RecognitionError> {
    let (pairs, rest) = pcm.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(RecognitionError::InvalidAudio(
            "PCM byte count must be even".to_string(),
        ));
    }
    Ok(pairs
        .iter()
        .map(|bytes| f32::from(i16::from_le_bytes(*bytes)) / 32768.0)
        .collect())
}

#[derive(Debug, PartialEq, Eq)]
pub struct SttConfig {
    pub model_dir: PathBuf,
    pub sha256: String,
    pub tokens_sha256: String,
}

/// All three variables set builds a config, none set means no recognition, anything else is an
/// error.
pub fn stt_config_from_lookup(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Option<SttConfig>, String> {
    let get = |name: &str| {
        lookup(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    match (
        get(MODEL_DIR_VAR),
        get(MODEL_SHA256_VAR),
        get(TOKENS_SHA256_VAR),
    ) {
        (None, None, None) => Ok(None),
        (Some(dir), Some(sha256), Some(tokens_sha256)) => Ok(Some(SttConfig {
            model_dir: PathBuf::from(dir),
            sha256,
            tokens_sha256,
        })),
        _ => Err(format!(
            "{MODEL_DIR_VAR}, {MODEL_SHA256_VAR} and {TOKENS_SHA256_VAR} must be set together"
        )),
    }
}

#[cfg(feature = "stt")]
impl Transcriber for dengjen_stt::Recognizer {
    fn transcribe(&self, samples: &[f32], sample_rate: i32) -> Result<String, RecognitionError> {
        self.recognize(samples, sample_rate)
            .map_err(|err| match err {
                dengjen_stt::SttError::InvalidAudio(reason) => {
                    RecognitionError::InvalidAudio(reason.to_string())
                }
                other => {
                    log::warn!("recognition failed: {other}");
                    RecognitionError::Failed
                }
            })
    }
}

/// Verifies the model and token digests before loading the recognizer.
#[cfg(feature = "stt")]
pub fn load_transcriber(config: Option<SttConfig>) -> Result<Option<Arc<dyn Transcriber>>, String> {
    let Some(config) = config else {
        return Ok(None);
    };
    dengjen_stt::verify_model(&config.model_dir, &config.sha256).map_err(|e| e.to_string())?;
    dengjen_stt::verify_tokens(&config.model_dir, &config.tokens_sha256)
        .map_err(|e| e.to_string())?;
    let recognizer =
        dengjen_stt::Recognizer::new(&config.model_dir, dengjen_stt::RecognizerConfig::default())
            .map_err(|e| e.to_string())?;
    Ok(Some(Arc::new(recognizer)))
}

/// A configured model without the `stt` feature is an error, never a silent no-op.
#[cfg(not(feature = "stt"))]
pub fn load_transcriber(config: Option<SttConfig>) -> Result<Option<Arc<dyn Transcriber>>, String> {
    config.map_or(Ok(None), |_| {
        Err(format!(
            "{MODEL_DIR_VAR} is set but this build lacks the `stt` feature"
        ))
    })
}
