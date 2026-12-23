#![cfg(all(feature = "ort-dylib", unix))]
//! Pins RULE-167: a non-UTF-8 `ORT_DYLIB_PATH` is used byte for byte. It has its own process
//! because it sets a process-wide variable.
use dengjen_core::{initialize, RuntimeSetup, RuntimeSetupError};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[test]
fn rule167_non_utf8_default_library_path_is_not_ignored() {
    let configured = OsStr::from_bytes(b"/dengjen-core-test-missing/\xff/libonnxruntime.so");
    std::env::set_var("ORT_DYLIB_PATH", configured);

    match initialize(RuntimeSetup::new("non-utf8")).unwrap_err() {
        RuntimeSetupError::LoadLibrary { path, .. } => assert_eq!(path, Path::new(configured)),
        other => panic!("expected LoadLibrary, got {other:?}"),
    }
}
