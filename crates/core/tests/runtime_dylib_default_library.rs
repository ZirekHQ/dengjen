#![cfg(feature = "ort-dylib")]
//! Pins RULE-167 and the no-panic rule: with `ORT_DYLIB_PATH` naming a missing file and no
//! library set on the setup, `initialize` and the lazy environment return an error, never a
//! panic. Own process.
use dengjen_core::{initialize, session_builder, RuntimeSetup, RuntimeSetupError};
use std::path::PathBuf;

const MISSING: &str = "/dengjen-core-test-missing/default-onnxruntime-does-not-exist.so";

fn point_default_library_at_missing_file() {
    std::env::set_var("ORT_DYLIB_PATH", MISSING);
}

#[test]
fn rule167_missing_default_library_is_a_load_library_error() {
    point_default_library_at_missing_file();
    let error = initialize(RuntimeSetup::new("dylib-default")).unwrap_err();
    match error {
        RuntimeSetupError::LoadLibrary { path, .. } => assert_eq!(path, PathBuf::from(MISSING)),
        other => panic!("expected LoadLibrary, got {other:?}"),
    }
}

#[test]
fn rule167_missing_default_library_fails_the_lazy_environment_without_panic() {
    point_default_library_at_missing_file();
    let Err(error) = session_builder() else {
        panic!("expected an error for a missing default library");
    };
    assert!(
        error
            .to_string()
            .starts_with("failed to load onnxruntime from `"),
        "{error}"
    );
}
