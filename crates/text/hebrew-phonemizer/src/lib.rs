//! Hebrew grapheme-to-phoneme conversion: vowel restoration, then IPA.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod diacritize;
mod ipa;
mod script;

pub use diacritize::{
    create_nakdimon_engine, create_nakdimon_engine_in, num_classes, NakdimonEngine,
};

use dengjen_tts_core::{DengjenResult, Phonemes};
use unicode_normalization::UnicodeNormalization;

/// Phonemizes `text` as one sentence, or none when nothing in it can be spoken.
///
/// # Errors
///
/// [`dengjen_tts_core::DengjenError::InferenceError`] when vowel restoration fails.
pub fn text_to_hebrew_phonemes(engine: &NakdimonEngine, text: &str) -> DengjenResult<Phonemes> {
    let written: String = text.nfc().collect();
    let pointed = diacritize::restore(engine, &written)?;
    let spoken: String = pointed
        .chars()
        .filter(|&c| !script::is_cantillation(c))
        .nfc()
        .collect();
    let ipa = ipa::to_ipa(&spoken);
    let sentence = Some(ipa).filter(|ipa| !ipa.is_empty());
    Ok(Phonemes::from(Vec::from_iter(sentence)))
}
