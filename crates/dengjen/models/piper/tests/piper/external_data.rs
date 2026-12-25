//! Models that keep their weights in a separate file.

use crate::common::{assert_error, fixture, Voice};
use dengjen_tts_core::ErrorCategory;
use std::path::Path;
use std::process::Command;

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

const CHILD_CONFIG: &str = "DENGJEN_PIPER_TEST_CHILD_CONFIG";

/// Runs `test` (its `module::name` path) again in a child process whose working directory is
/// `dir`, because the working directory is shared by all threads of a process.
fn run_in_child(test: &str, dir: &Path, config: &Path) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture"])
        .current_dir(dir)
        .env(CHILD_CONFIG, config)
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    let passed = output.status.success() && report.contains("1 passed");
    assert!(
        passed,
        "{report}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn approved_rule089_weights_are_never_read_from_the_working_directory() {
    if let Some(config) = std::env::var_os(CHILD_CONFIG) {
        let result = dengjen_tts_piper::from_config_path(config.as_ref());
        let error = result.err().expect("the weights file is outside the voice");
        let part = "weights in a separate file";
        return assert_error(&error, ErrorCategory::Inference, part);
    }
    let elsewhere = tempfile::tempdir().unwrap();
    copy_weights(elsewhere.path());
    let voice = Voice::one_shot("external_data");
    let test = "external_data::approved_rule089_weights_are_never_read_from_the_working_directory";
    run_in_child(test, elsewhere.path(), &voice.config_path());
}
