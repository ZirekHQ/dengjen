//! Voice catalogue, install and removal behind the voice-manager RPCs: configuration, error
//! mapping and the manager seam.

use dengjen_voices::{
    Config, Inventory, Progress, Transport, UreqTransport, Voice, VoiceError, VoiceManager,
    VoiceResult, STT_MODEL_TYPE,
};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::OwnedSemaphorePermit;
use tokio_stream::wrappers::ReceiverStream;
use tonic::Status;

const PROGRESS_BUFFER: usize = 16;

pub const VOICES_DIR_VAR: &str = "DENGJEN_GRPC_VOICES_DIR";
pub const CATALOGUE_URL_VAR: &str = "DENGJEN_GRPC_VOICES_CATALOGUE_URL";
pub const FILES_BASE_URL_VAR: &str = "DENGJEN_GRPC_VOICES_FILES_BASE_URL";
pub const MODEL_TYPE_VAR: &str = "DENGJEN_GRPC_VOICES_MODEL_TYPE";
const DEFAULT_MODEL_TYPE: &str = "piper";

pub trait VoiceStore: Send + Sync {
    fn fetch_catalogue(&self) -> VoiceResult<usize>;
    fn list(&self, language: Option<&str>) -> VoiceResult<Vec<Voice>>;
    fn inventory(&self) -> VoiceResult<Inventory>;
    fn remove(&self, key: &str) -> VoiceResult<()>;
    fn install(
        &self,
        key: &str,
        on_progress: &mut dyn FnMut(Progress),
        cancelled: &dyn Fn() -> bool,
    ) -> VoiceResult<()>;
}

impl<T: Transport> VoiceStore for VoiceManager<T> {
    fn fetch_catalogue(&self) -> VoiceResult<usize> {
        VoiceManager::fetch_catalogue(self)
    }

    fn list(&self, language: Option<&str>) -> VoiceResult<Vec<Voice>> {
        VoiceManager::list(self, language)
    }

    fn inventory(&self) -> VoiceResult<Inventory> {
        VoiceManager::inventory(self)
    }

    fn remove(&self, key: &str) -> VoiceResult<()> {
        VoiceManager::remove(self, key)
    }

    fn install(
        &self,
        key: &str,
        on_progress: &mut dyn FnMut(Progress),
        cancelled: &dyn Fn() -> bool,
    ) -> VoiceResult<()> {
        VoiceManager::install(self, key, on_progress, cancelled)
    }
}

/// Opens the voice directory over HTTP; a missing cached catalogue is logged, not an error.
pub fn open_store(config: Option<Config>) -> Result<Option<Arc<dyn VoiceStore>>, String> {
    let Some(config) = config else {
        return Ok(None);
    };
    let manager = VoiceManager::new(config, UreqTransport::new())
        .map_err(|error| format!("Could not open the voice directory: {error}"))?;
    if let Err(error) = manager.load_cached_catalogue() {
        log::info!("No cached voice catalogue: {error}");
    }
    Ok(Some(Arc::new(manager)))
}

async fn blocking<T: Send + 'static>(
    store: Arc<dyn VoiceStore>,
    work: impl FnOnce(&dyn VoiceStore) -> VoiceResult<T> + Send + 'static,
) -> Result<T, Status> {
    tokio::task::spawn_blocking(move || work(store.as_ref()))
        .await
        .map_err(|_| Status::internal("Voice task failed"))?
        .map_err(voice_status)
}

pub async fn fetch_catalogue(store: Arc<dyn VoiceStore>) -> Result<usize, Status> {
    blocking(store, |store| store.fetch_catalogue()).await
}

pub async fn list_voices(
    store: Arc<dyn VoiceStore>,
    language: Option<String>,
) -> Result<Vec<Voice>, Status> {
    blocking(store, move |store| store.list(language.as_deref())).await
}

pub async fn inventory(store: Arc<dyn VoiceStore>) -> Result<Inventory, Status> {
    blocking(store, |store| store.inventory()).await
}

pub async fn remove_voice(store: Arc<dyn VoiceStore>, key: String) -> Result<(), Status> {
    blocking(store, move |store| store.remove(&key)).await
}

/// The refusal for a catalogued voice whose declared size is over `max_bytes`. A key that is not
/// in the catalogue, or no catalogue, is left for the install itself to report.
fn oversize_status(store: &dyn VoiceStore, key: &str, max_bytes: u64) -> Option<Status> {
    let voices = store.list(None).ok()?;
    let voice = voices.iter().find(|voice| voice.key == key)?;
    (voice.total_bytes() > max_bytes).then(|| {
        Status::resource_exhausted(format!(
            "Voice {key} is {} bytes; the limit is {max_bytes} bytes",
            voice.total_bytes()
        ))
    })
}

/// Runs the install while holding `permit`, which is released before the last message is sent so
/// a client that sees the stream end can start the next install. A full buffer drops a progress
/// update, but the newest dropped one is sent last. The install stops once the client leaves.
pub fn install_voice(
    store: Arc<dyn VoiceStore>,
    key: String,
    permit: OwnedSemaphorePermit,
    max_bytes: u64,
) -> ReceiverStream<Result<Progress, Status>> {
    let (sender, receiver) = tokio::sync::mpsc::channel(PROGRESS_BUFFER);
    tokio::task::spawn_blocking(move || {
        let mut dropped = None;
        let outcome = match oversize_status(store.as_ref(), &key, max_bytes) {
            Some(refusal) => Err(refusal),
            None => store
                .install(
                    &key,
                    &mut |progress| {
                        dropped = match sender.try_send(Ok(progress)) {
                            Err(TrySendError::Full(_)) => Some(progress),
                            _ => None,
                        };
                    },
                    &|| sender.is_closed(),
                )
                .map_err(voice_status),
        };
        drop(permit);
        let last = match outcome {
            Ok(()) => dropped.map(Ok),
            Err(status) => Some(Err(status)),
        };
        if let Some(item) = last {
            // A client that already left needs no final message.
            let _ = sender.blocking_send(item);
        }
    });
    ReceiverStream::new(receiver)
}

/// No variable set means no voice manager. The `stt` model type needs only the directory; every
/// other model type also needs both URLs.
pub fn voices_config_from_lookup(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Option<Config>, String> {
    let get = |name: &str| {
        lookup(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let model_type = get(MODEL_TYPE_VAR).unwrap_or_else(|| DEFAULT_MODEL_TYPE.to_owned());
    let urls_required = model_type != STT_MODEL_TYPE;
    match [VOICES_DIR_VAR, CATALOGUE_URL_VAR, FILES_BASE_URL_VAR].map(get) {
        [None, None, None] => Ok(None),
        [Some(dir), catalogue, files]
            if !urls_required || (catalogue.is_some() && files.is_some()) =>
        {
            Ok(Some(Config {
                voices_dir: PathBuf::from(dir),
                model_type,
                catalogue_url: catalogue.unwrap_or_default(),
                files_base_url: files.unwrap_or_default(),
            }))
        }
        values => Err(missing_variables(values, urls_required)),
    }
}

fn missing_variables(values: [Option<String>; 3], urls_required: bool) -> String {
    let required = if urls_required { 3 } else { 1 };
    let missing: Vec<&str> = [VOICES_DIR_VAR, CATALOGUE_URL_VAR, FILES_BASE_URL_VAR]
        .into_iter()
        .zip(values)
        .take(required)
        .filter_map(|(name, value)| value.is_none().then_some(name))
        .collect();
    format!(
        "{} must be set together with the other voice variables",
        missing.join(", ")
    )
}

/// Logs the full error and returns one message per category. Messages about one voice name its key.
pub fn voice_status(error: VoiceError) -> Status {
    log::warn!("voice request failed: {}", crate::log_text::escaped(&error));
    match error {
        VoiceError::Busy(key) => {
            Status::aborted(format!("Voice {key} is being changed by another request"))
        }
        VoiceError::UnknownVoice(key) => Status::not_found(format!("Unknown voice: {key}")),
        VoiceError::NotInstalled(key) => Status::not_found(format!("Voice not installed: {key}")),
        VoiceError::InvalidKey(key) => {
            Status::invalid_argument(format!("Invalid voice key: {key}"))
        }
        VoiceError::NoCatalogue => {
            Status::failed_precondition("No voice catalogue is loaded; fetch it first")
        }
        VoiceError::CatalogueParse(_) | VoiceError::UnsafePath(_) => {
            Status::failed_precondition("The voice catalogue is invalid or has no valid signature")
        }
        VoiceError::OlderCatalogue(_) => Status::failed_precondition(
            "The voice catalogue is older than the one already downloaded",
        ),
        VoiceError::UnsupportedPhonemeType { key, phoneme_type } => {
            Status::failed_precondition(format!(
                "Voice {key} needs the phoneme type `{phoneme_type}`, which Dengjen does not support"
            ))
        }
        VoiceError::Network(_) => Status::unavailable("Could not reach the voice server"),
        VoiceError::DigestMismatch(_) | VoiceError::SizeMismatch(_) => {
            Status::data_loss("A downloaded voice file failed verification")
        }
        VoiceError::Cancelled => Status::cancelled("Voice request cancelled"),
        VoiceError::Io(..) => Status::internal("Voice storage error"),
    }
}
