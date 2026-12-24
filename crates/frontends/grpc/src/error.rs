use super::*;

#[derive(Debug)]
pub(super) enum DengjenGrpcError {
    DengjenError(DengjenError),
    VoiceNotFound(String),
    InvalidArgument(String),
    ResourceExhausted(String),
    FailedPrecondition(String),
    Unimplemented(String),
}

impl std::error::Error for DengjenGrpcError {}

impl std::fmt::Display for DengjenGrpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DengjenError(e) => write!(f, "{}", e),
            Self::VoiceNotFound(msg)
            | Self::InvalidArgument(msg)
            | Self::ResourceExhausted(msg)
            | Self::FailedPrecondition(msg)
            | Self::Unimplemented(msg) => write!(f, "{}", msg),
        }
    }
}

impl From<DengjenError> for DengjenGrpcError {
    fn from(err: DengjenError) -> Self {
        Self::DengjenError(err)
    }
}

impl From<RecognitionError> for DengjenGrpcError {
    fn from(err: RecognitionError) -> Self {
        match err {
            RecognitionError::InvalidAudio(msg) => Self::InvalidArgument(msg),
            RecognitionError::Failed => Self::DengjenError(DengjenError::InferenceError(
                "Recognition failed".to_string(),
            )),
        }
    }
}

pub(crate) fn request_failure_line(error: &DengjenError) -> String {
    let detail = format!("{}{}", error.message(), error.cause_chain());
    format!("request failed: {}", escaped(detail))
}

impl From<DengjenGrpcError> for Status {
    fn from(err: DengjenGrpcError) -> Self {
        match err {
            DengjenGrpcError::DengjenError(e) => {
                // Causes can carry OS and parser detail; clients get the category message only.
                log::warn!("{}", request_failure_line(&e));
                let msg = e.message().to_owned();
                match e.kind() {
                    DengjenError::FailedToLoadResource(_) => Status::aborted(msg),
                    DengjenError::PhonemizationError(_) => Status::aborted(msg),
                    DengjenError::InferenceError(_) => Status::internal(msg),
                    DengjenError::InvalidConfiguration(_) => Status::invalid_argument(msg),
                    DengjenError::UnsupportedOperation(_) => Status::unimplemented(msg),
                    _ => Status::unknown(msg),
                }
            }
            DengjenGrpcError::VoiceNotFound(msg) => Status::not_found(msg),
            DengjenGrpcError::InvalidArgument(msg) => Status::invalid_argument(msg),
            DengjenGrpcError::ResourceExhausted(msg) => Status::resource_exhausted(msg),
            DengjenGrpcError::FailedPrecondition(msg) => Status::failed_precondition(msg),
            DengjenGrpcError::Unimplemented(msg) => Status::unimplemented(msg),
        }
    }
}
