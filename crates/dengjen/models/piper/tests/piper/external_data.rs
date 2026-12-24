//! Models that keep their weights in a separate file.

use crate::common::{assert_error, fixture, Voice};
use dengjen_tts_core::ErrorCategory;
use std::path::Path;

const WEIGHTS: &str = "external_weights.data";

fn copy_weights(dir: &Path) {
    std::fs::copy(fixture(WEIGHTS), dir.join(WEIGHTS)).unwrap();
}

#[test]
fn rule171_missing_external_weights_are_an_inference_error() {
    let error = Voice::one_shot("external_data").load_error();
    assert_eq!(error.category(), ErrorCategory::Inference, "{error}");
}

#[test]
fn approved_rule171_a_model_with_weights_in_a_separate_file_is_refused() {
    let voice = Voice::one_shot("external_data");
    copy_weights(voice.dir.path());
    let part = "weights in a separate file";
    assert_error(&voice.load_error(), ErrorCategory::Inference, part);
}

#[test]
fn approved_rule089_weights_are_never_read_from_the_working_directory() {
    let elsewhere = tempfile::tempdir().unwrap();
    copy_weights(elsewhere.path());
    let voice = Voice::one_shot("external_data");
    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(elsewhere.path()).unwrap();
    let result = dengjen_tts_piper::from_config_path(&voice.config_path());
    std::env::set_current_dir(before).unwrap();
    let error = result.err().expect("the weights file is outside the voice");
    let part = "weights in a separate file";
    assert_error(&error, ErrorCategory::Inference, part);
}
