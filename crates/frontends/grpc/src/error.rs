//! Errors an RPC returns, and their gRPC statuses.

use crate::log_text::escaped;
use crate::recognition::RecognitionError;
use dengjen_tts_core::DengjenError;
use std::fmt;
use tonic::Status;

#[derive(Debug)]
pub enum GrpcError {
    /// An engine failure; the client sees only its category message.
    Engine(DengjenError),
    VoiceNotFound(String),
    InvalidArgument(String),
    ResourceExhausted(String),
    FailedPrecondition(String),
    Unimplemented(String),
}

pub type GrpcResult<T> = Result<T, GrpcError>;

impl std::error::Error for GrpcError {}

impl fmt::Display for GrpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(error) => write!(f, "{error}"),
            Self::VoiceNotFound(message)
            | Self::InvalidArgument(message)
            | Self::ResourceExhausted(message)
            | Self::FailedPrecondition(message)
            | Self::Unimplemented(message) => f.write_str(message),
        }
    }
}

impl From<DengjenError> for GrpcError {
    fn from(error: DengjenError) -> Self {
        Self::Engine(error)
    }
}

impl From<RecognitionError> for GrpcError {
    fn from(error: RecognitionError) -> Self {
        match error {
            RecognitionError::InvalidAudio(message) => Self::InvalidArgument(message),
            RecognitionError::Failed => Self::Engine(DengjenError::InferenceError(
                "Recognition failed".to_string(),
            )),
        }
    }
}

impl From<GrpcError> for Status {
    fn from(error: GrpcError) -> Self {
        match error {
            GrpcError::Engine(error) => engine_status(&error),
            GrpcError::VoiceNotFound(message) => Status::not_found(message),
            GrpcError::InvalidArgument(message) => Status::invalid_argument(message),
            GrpcError::ResourceExhausted(message) => Status::resource_exhausted(message),
            GrpcError::FailedPrecondition(message) => Status::failed_precondition(message),
            GrpcError::Unimplemented(message) => Status::unimplemented(message),
        }
    }
}

/// Logs the full cause chain, which can carry OS and parser detail, and returns the category
/// message only.
fn engine_status(error: &DengjenError) -> Status {
    log::warn!("{}", request_failure_line(error));
    let message = error.message().to_owned();
    match error.kind() {
        DengjenError::FailedToLoadResource(_) | DengjenError::PhonemizationError(_) => {
            Status::aborted(message)
        }
        DengjenError::InferenceError(_) => Status::internal(message),
        DengjenError::InvalidConfiguration(_) => Status::invalid_argument(message),
        DengjenError::UnsupportedOperation(_) => Status::unimplemented(message),
        _ => Status::unknown(message),
    }
}

fn request_failure_line(error: &DengjenError) -> String {
    let detail = format!("{}{}", error.message(), error.cause_chain());
    format!("request failed: {}", escaped(detail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_failure_line_names_its_cause_once() {
        for message in ["cannot read `a`", "cannot read `a`: denied"] {
            let error = DengjenError::FailedToLoadResource(message.into())
                .with_source(std::io::Error::other("denied"));
            assert_eq!(
                request_failure_line(&error),
                "request failed: cannot read `a`: denied"
            );
        }
    }
}
