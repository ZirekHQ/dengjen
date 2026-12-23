#![cfg(feature = "ort-dylib")]
//! Pins RULE-167: a library that cannot be loaded surfaces as `LoadLibrary`. Own process.
use dengjen_core::{initialize, RuntimeSetup, RuntimeSetupError};
use std::path::PathBuf;

#[test]
fn rule167_missing_library_is_a_load_library_error_with_the_path() {
    let missing = PathBuf::from("/dengjen-core-test-missing/libonnxruntime-does-not-exist.so");
    let error = initialize(RuntimeSetup::new("dylib").with_library(missing.clone())).unwrap_err();
    match error {
        RuntimeSetupError::LoadLibrary { path, .. } => assert_eq!(path, missing),
        other => panic!("expected LoadLibrary, got {other:?}"),
    }
}
