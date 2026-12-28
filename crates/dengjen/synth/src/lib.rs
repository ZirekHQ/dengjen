//! Turns text into speech with any [`DengjenModel`], whole or as a stream, and shapes the audio.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod chunk_trace;
mod model_type;
mod output_config;
mod pool;
mod realtime;
mod sentence_streams;
mod shaping;
mod synthesizer;

pub use dengjen_tts_core::*;
pub use model_type::{
    detect_model_type, load_voice_from_config_with, load_voice_with, read_model_type, ModelType,
};
pub use output_config::{AudioOutputConfig, MAX_APPENDED_SILENCE_MS};
pub use pool::{default_batch_size, synthesis_thread_pool};
pub use realtime::RealtimeSpeechStream;
pub use sentence_streams::{
    DengjenSpeechStreamBatched, DengjenSpeechStreamLazy, DengjenSpeechStreamParallel,
};
pub use synthesizer::{AudioChunkStream, DengjenSpeechSynthesizer, StreamMode};
