use super::*;

#[test]
fn voice_not_found_displays_its_message_verbatim() {
    let err = DengjenGrpcError::VoiceNotFound("no such voice".to_string());
    assert_eq!(err.to_string(), "no such voice");
}

#[test]
fn dengjen_error_display_delegates_to_the_wrapped_error() {
    let inner = DengjenError::OperationError("boom".to_string());
    let err = DengjenGrpcError::from(inner);
    assert_eq!(
        err.to_string(),
        DengjenError::OperationError("boom".to_string()).to_string()
    );
}

#[test]
fn voice_not_found_maps_to_status_not_found() {
    let status: Status = DengjenGrpcError::VoiceNotFound("x".to_string()).into();
    assert_eq!(status.code(), tonic::Code::NotFound);
    assert_eq!(status.message(), "x");
}

#[test]
fn failed_to_load_resource_maps_to_status_aborted() {
    let status: Status =
        DengjenGrpcError::from(DengjenError::FailedToLoadResource("x".into())).into();
    assert_eq!(status.code(), tonic::Code::Aborted);
}

#[test]
fn phonemization_error_maps_to_status_aborted() {
    let status: Status =
        DengjenGrpcError::from(DengjenError::PhonemizationError("x".into())).into();
    assert_eq!(status.code(), tonic::Code::Aborted);
}

#[test]
fn inference_error_maps_to_status_internal() {
    let status: Status = DengjenGrpcError::from(DengjenError::InferenceError("x".into())).into();
    assert_eq!(status.code(), tonic::Code::Internal);
}

#[test]
fn sanitized_load_errors_cannot_be_told_apart() {
    let path = std::path::Path::new("/secret/path");
    let errors = [
        DengjenGrpcError::from(DengjenError::InvalidConfiguration("/secret/path".into())),
        DengjenGrpcError::from(DengjenError::FailedToLoadResource("/secret/path".into())),
        DengjenGrpcError::VoiceNotFound("/secret/path".into()),
    ];

    let answers: Vec<_> = errors
        .into_iter()
        .map(|err| Status::from(sanitize_load_error(path, err)))
        .map(|status| (status.code(), status.message().to_owned()))
        .collect();

    assert!(
        answers.windows(2).all(|pair| pair[0] == pair[1]),
        "{answers:?}"
    );
    assert!(!answers[0].1.contains("/secret"));
}

#[test]
fn a_forged_path_cannot_split_the_load_failure_log_line() {
    let path = std::path::Path::new("/v/a\n[ERROR] forged line\r\n/b.json");
    let err =
        DengjenGrpcError::VoiceNotFound(format!("Config file `{}` was refused", path.display()));

    let line = load_failure_line(path, &err);

    assert!(!line.contains(['\n', '\r']), "{line:?}");
    assert!(line.starts_with("LoadVoice failed for `/v/a\\n[ERROR] forged line"));
}

#[test]
fn sanitizing_keeps_a_resource_exhausted_error_distinct() {
    let err = DengjenGrpcError::ResourceExhausted("full".into());

    let status = Status::from(sanitize_load_error(std::path::Path::new("/x"), err));

    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[test]
fn invalid_configuration_maps_to_status_invalid_argument() {
    let status: Status =
        DengjenGrpcError::from(DengjenError::InvalidConfiguration("x".into())).into();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[test]
fn unsupported_operation_maps_to_status_unimplemented() {
    let status: Status =
        DengjenGrpcError::from(DengjenError::UnsupportedOperation("x".into())).into();
    assert_eq!(status.code(), tonic::Code::Unimplemented);
}

#[test]
fn operation_error_maps_to_status_unknown() {
    let status: Status = DengjenGrpcError::from(DengjenError::OperationError("x".into())).into();
    assert_eq!(status.code(), tonic::Code::Unknown);
}

#[test]
fn a_request_failure_line_names_its_cause_once() {
    for message in ["cannot read `a`", "cannot read `a`: denied"] {
        let error = DengjenError::FailedToLoadResource(message.into())
            .with_source(std::io::Error::other("denied"));
        assert_eq!(
            crate::error::request_failure_line(&error),
            "request failed: cannot read `a`: denied"
        );
    }
}
