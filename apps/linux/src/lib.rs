//! The Dengjen app for Linux without its window: voices, the engine, the reading state
//! machine, audio playback, the text from files and the clipboard, and the window's reaction
//! to speech events.
#![forbid(unsafe_code)]

pub mod engine;
pub mod playback;
pub mod prosody;
pub mod reader;
pub mod session;
pub mod source;
pub mod text;
pub mod voices;
