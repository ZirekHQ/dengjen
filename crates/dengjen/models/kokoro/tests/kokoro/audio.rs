//! Speaking, the audio that the echo network must return, and exact errors.

use crate::common::{Model, STYLE_ROWS};
use dengjen_tts_core::{DengjenError, ErrorCategory};
use std::path::PathBuf;

const REAL_VOICE_VARIABLE: &str = "DENGJEN_KOKORO_TEST_VOICE_CONFIG";

pub fn speak(model: &Model, phonemes: &str) -> Vec<f32> {
    model
        .speak_one_sentence(phonemes.to_string())
        .unwrap()
        .samples
        .into_vec()
}

/// What the echo network returns for one piece of `tokens`, spoken by the voice at `voice`.
pub fn echoed(tokens: &[i64], voice: usize) -> Vec<f32> {
    let row = (tokens.len() + 1).min(STYLE_ROWS - 1);
    let style = (row + 1000 * voice) as f32;
    let ids = std::iter::once(0).chain(tokens.iter().copied()).chain([0]);
    ids.map(|id| id as f32).chain([style, style, 1.0]).collect()
}

pub fn assert_error(error: &DengjenError, category: ErrorCategory, message: &str) {
    assert_eq!(error.category(), category, "{error}");
    assert_eq!(error.message(), message);
}

/// The config of the real Kokoro v1.0 voice, or `None` with a printed message when none is set.
pub fn real_voice_config() -> Option<PathBuf> {
    let config = std::env::var_os(REAL_VOICE_VARIABLE).map(PathBuf::from);
    if config.is_none() {
        println!("SKIP: {REAL_VOICE_VARIABLE} is not set");
    }
    config
}
