//! Tests of `load_network`. `crates/dengjen/models/kokoro/tests/fixtures` holds the script that
//! generates the fixtures.

use dengjen_core::ConfinedReadError;
use dengjen_tts_core::{load_network, NetworkLoadError};
use std::error::Error;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn folder_with(names: &[&str]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for name in names {
        std::fs::copy(fixture(name), folder.path().join(name)).unwrap();
    }
    folder
}

fn load_error(folder: &Path, relative: &str) -> NetworkLoadError {
    load_network(folder, relative).expect_err("the network must not load")
}

#[test]
fn a_network_inside_the_folder_loads() {
    let folder = folder_with(&["echo.onnx"]);
    let session = load_network(folder.path(), "echo.onnx").unwrap();
    assert_eq!((session.inputs().len(), session.outputs().len()), (3, 1));
}

#[test]
fn a_network_with_separate_weights_is_refused_even_when_they_lie_beside_it() {
    let folder = folder_with(&["external_data.onnx", "external_weights.data"]);
    let error = load_error(folder.path(), "external_data.onnx");
    assert!(
        matches!(error, NetworkLoadError::SeparateWeights),
        "{error:?}"
    );
    assert!(error.to_string().contains("export it as one file"));
}

#[test]
fn separate_weights_are_refused_wherever_the_network_says_they_lie() {
    let names = [
        "external_parent.onnx",
        "external_absolute.onnx",
        "external_memory.onnx",
        "external_constant.onnx",
        "external_subgraph.onnx",
    ];
    let folder = folder_with(&names);
    for name in names {
        let error = load_error(folder.path(), name);
        assert!(
            matches!(error, NetworkLoadError::SeparateWeights),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn a_damaged_network_is_a_session_error() {
    let folder = tempfile::tempdir().unwrap();
    for content in ["", "not a network"] {
        std::fs::write(folder.path().join("model.onnx"), content).unwrap();
        let error = load_error(folder.path(), "model.onnx");
        assert!(matches!(error, NetworkLoadError::Session(_)), "{error:?}");
        assert!(error.source().is_some());
    }
}

#[test]
fn a_network_in_the_ort_format_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let content = b"\x18\0\0\0ORTM\0\0\0\0";
    std::fs::write(folder.path().join("model.ort"), content).unwrap();
    let error = load_error(folder.path(), "model.ort");
    assert!(matches!(error, NetworkLoadError::OrtFormat), "{error:?}");
    assert!(error.to_string().contains("export it as an ONNX file"));
}

#[test]
fn a_missing_network_is_a_read_error() {
    let folder = tempfile::tempdir().unwrap();
    let error = load_error(folder.path(), "model.onnx");
    assert!(
        matches!(error, NetworkLoadError::Read(ConfinedReadError::Io { .. })),
        "{error:?}"
    );
}

#[test]
fn a_path_that_climbs_out_of_the_folder_is_refused() {
    let folder = folder_with(&["echo.onnx"]);
    let voice = folder.path().join("voice");
    std::fs::create_dir(&voice).unwrap();
    let error = load_error(&voice, "../echo.onnx");
    assert!(
        matches!(error, NetworkLoadError::Read(ConfinedReadError::Escapes(_))),
        "{error:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_link_to_a_network_outside_the_folder_is_refused() {
    let (outside, voice) = (folder_with(&["echo.onnx"]), tempfile::tempdir().unwrap());
    let link = voice.path().join("model.onnx");
    std::os::unix::fs::symlink(outside.path().join("echo.onnx"), link).unwrap();
    let error = load_error(voice.path(), "model.onnx");
    assert!(
        matches!(error, NetworkLoadError::Read(ConfinedReadError::Escapes(_))),
        "{error:?}"
    );
}
