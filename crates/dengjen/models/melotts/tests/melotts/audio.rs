//! Speaking, the audio that the echo network must return, and exact errors.

use crate::common::Model;
use dengjen_tts_core::{DengjenError, ErrorCategory};

/// The config values of the default voice: noise_scale, length_scale, noise_scale_w.
pub const SCALES: [f32; 3] = [0.5, 1.5, 0.25];

pub fn speak(model: &Model, phonemes: &str) -> Vec<f32> {
    model
        .speak_one_sentence(phonemes.to_string())
        .unwrap()
        .samples
        .into_vec()
}

/// What the echo network returns for these inputs.
pub fn echoed(ids: &[i64], tones: &[i64], speaker: i64, scales: [f32; 3]) -> Vec<f32> {
    let length = [ids.len() as i64];
    let integers = ids.iter().chain(&length).chain(tones).chain([&speaker]);
    integers.map(|&n| n as f32).chain(scales).collect()
}

/// The echo of the sentence `a` with tone `_`.
pub fn echoed_a(speaker: i64, scales: [f32; 3]) -> Vec<f32> {
    echoed(&[1, 4, 3, 2], &[20; 4], speaker, scales)
}

pub fn assert_error(error: &DengjenError, category: ErrorCategory, message: &str) {
    assert_eq!(error.category(), category, "{error}");
    assert_eq!(error.message(), message);
}
