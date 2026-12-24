//! Helpers for the text side: phonemes and phonemization errors.

use crate::common::Model;
use dengjen_tts_core::DengjenError;

/// eSpeak keeps global state, so every test that reaches it holds this lock.
#[cfg(feature = "espeak")]
pub fn lock_espeak() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn result(model: &Model, text: &str) -> Result<Vec<String>, DengjenError> {
    model.phonemize_text(text).map(|p| p.sentences().to_vec())
}

#[cfg(any(feature = "espeak", feature = "japanese"))]
pub fn sentences(model: &Model, text: &str) -> Vec<String> {
    result(model, text).unwrap()
}

pub fn assert_phonemization_message<T: std::fmt::Debug>(
    result: Result<T, DengjenError>,
    message: &str,
) {
    assert!(
        matches!(&result, Err(e) if matches!(e.kind(), DengjenError::PhonemizationError(m) if m == message)),
        "expected `{message}`, got {result:?}"
    );
}
