use crate::common::*;
use std::path::Path;

fn core_fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dengjen/core/tests/fixtures")
        .join(name)
}

#[test]
fn sec013_a_network_with_separate_weights_is_refused() {
    let dir = ModelDir::identity().write();
    for (from, to) in [
        ("external_data.onnx", "g2pw.onnx"),
        ("external_weights.data", "external_weights.data"),
    ] {
        std::fs::copy(core_fixture(from), dir.path().join(to)).expect("copy fixture");
    }
    let error = create_error(&dir).to_string();
    assert!(
        error.contains("Failed to initialize the g2pW inference session: "),
        "{error}"
    );
    assert!(error.contains("separate file"), "{error}");
}

#[cfg(unix)]
#[test]
fn sec014_a_file_linked_from_outside_the_model_dir_is_refused() {
    for file in [
        "MONOPHONIC_CHARS.txt",
        "POLYPHONIC_CHARS.txt",
        "char_bopomofo_dict.json",
        "bopomofo_to_pinyin_wo_tune_dict.json",
        "g2pw.onnx",
        "tokenizer.json",
    ] {
        let dir = ModelDir::identity().write();
        let outside = tempfile::tempdir().expect("temp dir");
        let target = outside.path().join(file);
        std::fs::rename(dir.path().join(file), &target).expect("move");
        std::os::unix::fs::symlink(&target, dir.path().join(file)).expect("link");
        let error = create_error(&dir).to_string();
        assert!(
            error.contains("must be a relative path inside its base directory"),
            "{file}: {error}"
        );
        assert!(error.contains(file), "{file}: {error}");
    }
}
