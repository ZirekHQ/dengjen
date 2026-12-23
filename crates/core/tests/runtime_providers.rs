#![cfg(feature = "ort-providers")]
//! Pins RULE-167 (provider registration on the shared environment). Own process.
use dengjen_core::{execution_providers, session_builder};

#[test]
fn rule167_execution_providers_count_matches_enabled_gpu_features() {
    let expected = usize::from(cfg!(feature = "cuda"))
        + usize::from(cfg!(feature = "directml"))
        + usize::from(cfg!(feature = "coreml"));
    assert_eq!(execution_providers().len(), expected);
}

#[test]
#[cfg(not(any(feature = "cuda", feature = "directml", feature = "coreml")))]
fn rule167_execution_providers_is_empty_without_gpu_features() {
    assert!(execution_providers().is_empty());
}

#[test]
fn rule167_session_builder_is_available_repeatedly() {
    assert!(session_builder().is_ok());
    assert!(session_builder().is_ok());
}
