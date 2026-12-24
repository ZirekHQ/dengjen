//! The gRPC service state: loaded voices, admission caps and optional recognition and voice
//! management.

use crate::admission::Admission;
use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::limits::Limits;
use crate::options;
use crate::recognition::Transcriber;
use crate::voice_roots::VoiceRoots;
use crate::voices::VoiceStore;
use dengjen_tts::DengjenSpeechSynthesizer;
use dengjen_tts_core::{read_ignoring_poison, write_ignoring_poison, DengjenModel};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, RwLock};
use xxhash_rust::xxh3::xxh3_64;

type Synthesizer = Arc<DengjenSpeechSynthesizer>;

pub struct DengjenGrpcService {
    voices: RwLock<HashMap<String, Synthesizer>>,
    pub(crate) admission: Admission,
    transcriber: Option<Arc<dyn Transcriber>>,
    voice_store: Option<Arc<dyn VoiceStore>>,
    pub(crate) voice_roots: VoiceRoots,
}

/// The key of the voice whose config is at `canonical_path`: 16 lowercase hex digits of the
/// path's XXH3-64 hash.
pub fn voice_key_of(canonical_path: &Path) -> String {
    format!(
        "{:016x}",
        xxh3_64(canonical_path.to_string_lossy().as_bytes())
    )
}

impl DengjenGrpcService {
    /// A service with no voices, no recognizer, no voice store, and loading open to any path.
    pub fn new(limits: Limits) -> Self {
        Self {
            voices: RwLock::new(HashMap::new()),
            admission: Admission::new(limits),
            transcriber: None,
            voice_store: None,
            voice_roots: VoiceRoots::default(),
        }
    }

    pub fn with_transcriber(self, transcriber: Option<Arc<dyn Transcriber>>) -> Self {
        Self {
            transcriber,
            ..self
        }
    }

    pub fn with_voice_store(self, voice_store: Option<Arc<dyn VoiceStore>>) -> Self {
        Self {
            voice_store,
            ..self
        }
    }

    pub fn with_voice_roots(self, voice_roots: VoiceRoots) -> Self {
        Self {
            voice_roots,
            ..self
        }
    }

    pub(crate) fn voice_store(&self) -> GrpcResult<Arc<dyn VoiceStore>> {
        self.voice_store.clone().ok_or_else(|| {
            GrpcError::FailedPrecondition("No voice catalogue is configured".to_owned())
        })
    }

    pub(crate) fn transcriber(&self) -> GrpcResult<Arc<dyn Transcriber>> {
        self.transcriber.clone().ok_or_else(|| {
            if cfg!(feature = "stt") {
                GrpcError::FailedPrecondition(
                    "No speech recognition model is configured".to_owned(),
                )
            } else {
                GrpcError::Unimplemented(
                    "This build does not include speech recognition".to_owned(),
                )
            }
        })
    }

    pub(crate) fn voice(&self, voice_key: &str) -> GrpcResult<Synthesizer> {
        read_ignoring_poison(&self.voices)
            .get(voice_key)
            .cloned()
            .ok_or_else(|| {
                GrpcError::VoiceNotFound(format!(
                    "A voice with the key `{voice_key}` has not been loaded"
                ))
            })
    }

    pub(crate) fn descriptor_of(&self, voice_key: &str) -> GrpcResult<grpc::VoiceDescriptor> {
        let voice = self.voice(voice_key)?;
        options::descriptor(voice_key.to_owned(), voice.as_ref())
    }

    /// The descriptor of `voice_key`, or `None` when no voice is loaded under it.
    pub(crate) fn loaded_descriptor(
        &self,
        voice_key: &str,
    ) -> Option<GrpcResult<grpc::VoiceDescriptor>> {
        let voice = read_ignoring_poison(&self.voices).get(voice_key).cloned()?;
        Some(options::descriptor(voice_key.to_owned(), voice.as_ref()))
    }

    /// Registers `model` under `voice_key` within the voice cap. When the key is already loaded,
    /// the voice registered first stays and `model` is dropped.
    pub(crate) fn register(
        &self,
        voice_key: String,
        model: Arc<dyn DengjenModel + Send + Sync>,
    ) -> GrpcResult<grpc::VoiceDescriptor> {
        let candidate = Arc::new(DengjenSpeechSynthesizer::new(model)?);
        let voice = {
            let mut voices = write_ignoring_poison(&self.voices);
            if !voices.contains_key(&voice_key) {
                self.admission.check_voice_count(voices.len())?;
            }
            Arc::clone(voices.entry(voice_key.clone()).or_insert(candidate))
        };
        options::descriptor(voice_key, voice.as_ref())
    }
}
