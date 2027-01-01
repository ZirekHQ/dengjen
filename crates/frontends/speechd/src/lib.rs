//! Speech Dispatcher output module: the protocol session over any [`Backend`], and the
//! [`engine::Engine`] backend that speaks with installed Piper voices.

#![forbid(unsafe_code)]

mod backend;
pub mod engine;
mod input;
pub mod log_text;
mod playback;
mod protocol;
mod reply;
mod session;
mod settings;
mod ssml;
mod utterance;
pub mod voices;

pub use backend::{Audio, Backend, Chunks, VoiceInfo};
pub use session::run;
pub use settings::Settings;

/// The most bytes one input line, or one data block with its line breaks, may hold.
pub const MAX_INPUT_BYTES: usize = 1024 * 1024;
