#![cfg(feature = "ort-dylib")]
//! Pins RULE-167: after a library was loaded, a retry that names another one fails instead of
//! running on the first. Skips only when `ORT_DYLIB_PATH` is unset. Own process, because the
//! loaded library is process-wide.
use dengjen_core::{environment, initialize, RuntimeSetup, RuntimeSetupError};
use std::path::PathBuf;

/// Makes the environment build fail after the library has loaded.
const INVALID_NAME: &str = "nul\0name";

#[test]
fn rule167_a_retry_cannot_switch_the_loaded_library() {
    let Some(library) = std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from) else {
        println!("skipping: ORT_DYLIB_PATH is not set");
        return;
    };
    let first = initialize(RuntimeSetup::new(INVALID_NAME).with_library(library.clone()));
    assert!(
        matches!(first, Err(RuntimeSetupError::Build(_))),
        "{first:?}"
    );

    let other = PathBuf::from("/dengjen-core-test-missing/another-onnxruntime.so");
    match initialize(RuntimeSetup::new("other").with_library(other.clone())) {
        Err(RuntimeSetupError::LibraryAlreadyLoaded { loaded, requested }) => {
            let library_file = std::fs::canonicalize(&library).unwrap_or(library);
            assert_eq!((loaded, requested), (library_file, other));
        }
        outcome => panic!("expected LibraryAlreadyLoaded, got {outcome:?}"),
    }

    std::env::set_var("ORT_DYLIB_PATH", "/dengjen-core-test-missing/default.so");
    environment().expect("a setup that names no library reuses the loaded one");
}
