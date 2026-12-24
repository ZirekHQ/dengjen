//! A binary of its own, because the test changes the working directory of the process.

use dengjen_tts_core::{load_network, NetworkLoadError};
use std::path::Path;

#[test]
fn separate_weights_in_the_working_directory_are_not_used() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let (voice, working) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (network, weights) = ("external_data.onnx", "external_weights.data");
    std::fs::copy(fixtures.join(network), voice.path().join(network)).unwrap();
    std::fs::copy(fixtures.join(weights), working.path().join(weights)).unwrap();

    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(working.path()).unwrap();
    let result = load_network(voice.path(), network);
    std::env::set_current_dir(before).unwrap();

    let error = result.expect_err("the network must not load");
    assert!(
        matches!(error, NetworkLoadError::SeparateWeights),
        "{error:?}"
    );
}
