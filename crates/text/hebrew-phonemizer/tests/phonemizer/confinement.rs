use crate::common::{fixture, message};
use dengjen_hebrew_phonemizer::create_nakdimon_engine;
use std::path::{Path, PathBuf};

fn core_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dengjen/core/tests/fixtures")
        .join(name)
}

fn load_failure(model: &Path) -> String {
    let error = message(create_nakdimon_engine(model).err().expect("must fail"));
    assert!(
        error.starts_with("Failed to initialize the Nakdimon inference session: "),
        "{error}"
    );
    error
}

#[test]
fn sec013_a_network_with_separate_weights_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    for name in ["external_data.onnx", "external_weights.data"] {
        std::fs::copy(core_fixture(name), dir.path().join(name)).expect("copy fixture");
    }
    let error = load_failure(&dir.path().join("external_data.onnx"));
    assert!(error.contains("separate file"), "{error}");
}

#[cfg(unix)]
#[test]
fn sec013_a_network_linked_from_outside_its_folder_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let link = dir.path().join("linked.onnx");
    std::os::unix::fs::symlink(fixture("none"), &link).expect("link");
    let error = load_failure(&link);
    assert!(
        error.contains("`linked.onnx` must be a relative path inside its base directory"),
        "{error}"
    );
}
