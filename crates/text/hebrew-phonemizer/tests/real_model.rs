//! Runs only when `DENGJEN_NAKDIMON_TEST_MODEL_PATH` names a real Nakdimon model.

use dengjen_hebrew_phonemizer::{create_nakdimon_engine, text_to_hebrew_phonemes};
use std::path::Path;

const UNPOINTED: &str = "\u{05E9}\u{05DC}\u{05D5}\u{05DD}";

#[test]
fn real_model_restores_points_and_phonemizes() {
    let Some(model_path) = std::env::var_os("DENGJEN_NAKDIMON_TEST_MODEL_PATH") else {
        eprintln!("skipping: DENGJEN_NAKDIMON_TEST_MODEL_PATH not set");
        return;
    };
    let engine = create_nakdimon_engine(Path::new(&model_path)).expect("model must load");

    let pointed = engine.diacritize(UNPOINTED).expect("model must run");
    let phonemes = text_to_hebrew_phonemes(&engine, UNPOINTED).expect("phonemization");

    assert_ne!(pointed, UNPOINTED);
    assert_eq!(phonemes.num_sentences(), 1);
}
