//! Voice catalogue, resumable verified download, install and removal.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod archive;
pub mod catalogue;
pub mod digest;
mod download;
mod durable;
pub mod error;
mod idle;
pub mod layout;
pub mod manager;
mod progress;
mod resume;
mod signature;
mod source;
mod speech;
mod store;
pub mod transport;
mod validate;

pub use catalogue::{Catalogue, Language, Voice, VoiceFile, PIPER_PHONEME_TYPES};
pub use digest::Digest;
pub use error::{VoiceError, VoiceResult};
pub use layout::{
    config_path, installed_config_path, language_matches, model_path, resolve_voices_dir,
    PIPER_CATALOGUE_URL, PIPER_FILES_BASE_URL, PIPER_MODEL_TYPE, VOICES_DIR_ENV,
};
pub use manager::{Config, Progress, VoiceManager};
pub use speech::{STT_FILES_BASE_URL, STT_MODEL_TYPE};
pub use store::{InstalledVoice, Inventory};
pub use transport::{Response, Transport, UreqTransport};
pub use validate::is_valid_key;
