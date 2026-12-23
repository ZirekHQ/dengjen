//! RULE-167: a setup failure converts into `ort::Error`, so callers returning `ort::Result`
//! can propagate it with `?`.
#![cfg(feature = "ort-providers")]

use dengjen_core::RuntimeSetupError;

fn propagate(error: RuntimeSetupError) -> ort::Result<()> {
    Err(error)?
}

#[test]
fn rule167_already_initialized_keeps_its_message_as_an_ort_error() {
    let converted = propagate(RuntimeSetupError::AlreadyInitialized).unwrap_err();
    assert_eq!(
        converted.to_string(),
        "the onnxruntime environment is already initialized"
    );
}

#[test]
fn rule167_build_failure_passes_the_ort_error_through_unchanged() {
    let source = ort::Error::new("refused by onnxruntime");
    let converted = propagate(RuntimeSetupError::Build(source)).unwrap_err();
    assert_eq!(converted.to_string(), "refused by onnxruntime");
}
