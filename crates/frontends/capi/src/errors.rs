//! Error codes and the failures the C API reports through `ExternError`.

use dengjen_tts_core::DengjenError;
use ffi_support::{ErrorCode, ExternError};
use std::fmt;

/// Codes written to `ExternError.code`, beside `ffi_support`'s `SUCCESS`, `PANIC` and
/// `INVALID_HANDLE`.
pub mod error_codes {
    pub const INVALID_SYNTHESIS_MODE: i32 = 16;
    pub const FAILED_TO_LOAD_RESOURCE: i32 = 17;
    pub const PHONEMIZATION_ERROR: i32 = 18;
    pub const OPERATION_ERROR: i32 = 19;
    pub const INVALID_UTF8_SEQUENCE: i32 = 20;
    pub const UNKNOWN_ERROR: i32 = 21;
    pub const NULL_POINTER: i32 = 22;
    pub const INFERENCE_ERROR: i32 = 23;
    pub const INVALID_CONFIGURATION: i32 = 24;
    pub const UNSUPPORTED_OPERATION: i32 = 25;
}

/// A failure of one C API call.
#[derive(Debug)]
pub(crate) enum FfiError {
    NullPointer(&'static str),
    InvalidUtf8,
    InvalidSynthesisMode,
    /// The voice handle was unloaded, or never returned by the library.
    InvalidHandle,
    InvalidConfiguration(String),
    Operation(String),
    Engine(DengjenError),
}

impl FfiError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::NullPointer(_) => ErrorCode::new(error_codes::NULL_POINTER),
            Self::InvalidUtf8 => ErrorCode::new(error_codes::INVALID_UTF8_SEQUENCE),
            Self::InvalidSynthesisMode => ErrorCode::new(error_codes::INVALID_SYNTHESIS_MODE),
            Self::InvalidHandle => ErrorCode::INVALID_HANDLE,
            Self::InvalidConfiguration(_) => ErrorCode::new(error_codes::INVALID_CONFIGURATION),
            Self::Operation(_) => ErrorCode::new(error_codes::OPERATION_ERROR),
            Self::Engine(error) => ErrorCode::new(engine_code(error)),
        }
    }
}

fn engine_code(error: &DengjenError) -> i32 {
    match error.kind() {
        DengjenError::FailedToLoadResource(_) => error_codes::FAILED_TO_LOAD_RESOURCE,
        DengjenError::PhonemizationError(_) => error_codes::PHONEMIZATION_ERROR,
        DengjenError::InferenceError(_) => error_codes::INFERENCE_ERROR,
        DengjenError::InvalidConfiguration(_) => error_codes::INVALID_CONFIGURATION,
        DengjenError::UnsupportedOperation(_) => error_codes::UNSUPPORTED_OPERATION,
        _ => error_codes::OPERATION_ERROR,
    }
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NullPointer(name) => write!(f, "parameter `{name}` must not be null"),
            Self::InvalidUtf8 => f.write_str("input string is not valid UTF-8"),
            Self::InvalidSynthesisMode => f.write_str("synthesis mode is not a recognized value"),
            Self::InvalidHandle => f.write_str(
                "voice handle is not loaded: it was unloaded or never returned by \
                 libdengjenLoadVoiceFromConfigPath",
            ),
            Self::InvalidConfiguration(message) | Self::Operation(message) => f.write_str(message),
            Self::Engine(error) => write!(f, "{}{}", error.message(), error.cause_chain()),
        }
    }
}

impl From<DengjenError> for FfiError {
    fn from(error: DengjenError) -> Self {
        Self::Engine(error)
    }
}

impl From<FfiError> for ExternError {
    fn from(error: FfiError) -> Self {
        ExternError::new_error(error.code(), error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_message_names_its_cause_once() {
        for message in ["cannot read `a`", "cannot read `a`: denied"] {
            let error = DengjenError::FailedToLoadResource(message.into())
                .with_source(std::io::Error::other("denied"));
            assert_eq!(FfiError::from(error).to_string(), "cannot read `a`: denied");
        }
    }
}
