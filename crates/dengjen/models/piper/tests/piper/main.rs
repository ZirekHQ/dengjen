//! Characterization tests for the Piper backend. See `tests/README.md`.

mod common;
mod phonemize_common;

mod approved_changes;
mod config;
#[cfg(feature = "espeak")]
mod espeak_reference;
mod external_data;
mod id_encoding;
mod interrupt;
mod loading;
mod model_inputs;
mod phonemize_arabic;
mod phonemize_encoding;
mod phonemize_engines;
mod phonemize_japanese;
mod phonemize_selection;
mod real_voices;
mod streaming;
mod tracing_targets;
