use super::*;
use recognition::{RecognitionError, Transcriber};

struct FakeTranscriber(Result<String, RecognitionError>);

impl Transcriber for FakeTranscriber {
    fn transcribe(&self, _: &[f32], _: i32) -> Result<String, RecognitionError> {
        self.0.clone()
    }
}

struct EchoShape;

impl Transcriber for EchoShape {
    fn transcribe(&self, samples: &[f32], rate: i32) -> Result<String, RecognitionError> {
        Ok(format!("{}:{rate}", samples.len()))
    }
}

fn service_with(transcriber: impl Transcriber + 'static, limits: Limits) -> DengjenGrpcService {
    DengjenGrpcService::with_limits(limits).with_transcriber(Some(Arc::new(transcriber)))
}

fn request(pcm: Vec<u8>, sample_rate: u32) -> Request<grpc::RecognizeRequest> {
    Request::new(grpc::RecognizeRequest {
        pcm_s16le: pcm,
        sample_rate,
    })
}

#[tokio::test]
async fn recognize_returns_the_transcript() {
    let service = service_with(FakeTranscriber(Ok("silav".to_string())), Limits::default());
    let reply = service
        .recognize(request(vec![0; 4], 16_000))
        .await
        .unwrap();
    assert_eq!(reply.into_inner().text, "silav");
}

#[tokio::test]
async fn recognize_passes_decoded_sample_count_and_rate_through() {
    let service = service_with(EchoShape, Limits::default());
    let reply = service
        .recognize(request(vec![0; 8], 44_100))
        .await
        .unwrap();
    assert_eq!(reply.into_inner().text, "4:44100");
}

#[tokio::test]
async fn recognize_rejects_an_odd_byte_count() {
    let service = service_with(EchoShape, Limits::default());
    let status = service
        .recognize(request(vec![0; 3], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn recognize_rejects_a_sample_rate_above_i32_max() {
    let service = service_with(EchoShape, Limits::default());
    let status = service
        .recognize(request(vec![0; 4], u32::MAX))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn recognize_maps_invalid_audio_to_invalid_argument_and_keeps_the_reason() {
    let reason = RecognitionError::InvalidAudio("shorter than 25 ms".to_string());
    let service = service_with(FakeTranscriber(Err(reason)), Limits::default());
    let status = service
        .recognize(request(vec![0; 4], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
    assert_eq!(status.message(), "shorter than 25 ms");
}

#[tokio::test]
async fn recognize_maps_a_decode_failure_to_internal() {
    let service = service_with(
        FakeTranscriber(Err(RecognitionError::Failed)),
        Limits::default(),
    );
    let status = service
        .recognize(request(vec![0; 4], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::Internal);
}

#[tokio::test]
async fn recognize_is_rejected_when_no_recognition_slot_is_free() {
    let service = service_with(
        EchoShape,
        Limits {
            max_concurrent_recognition: 1,
            ..Limits::default()
        },
    );
    let _held = service.acquire_recognition_permit().unwrap();
    let status = service
        .recognize(request(vec![0; 4], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[tokio::test]
async fn recognize_frees_its_slot_after_a_decode_error() {
    let service = service_with(
        FakeTranscriber(Err(RecognitionError::Failed)),
        Limits {
            max_concurrent_recognition: 1,
            ..Limits::default()
        },
    );
    for _ in 0..2 {
        let status = service
            .recognize(request(vec![0; 4], 16_000))
            .await
            .unwrap_err();
        assert_eq!(status.code(), tonic::Code::Internal);
    }
}

#[tokio::test]
async fn recognize_takes_a_slot_before_decoding_the_audio() {
    let service = service_with(
        EchoShape,
        Limits {
            max_concurrent_recognition: 1,
            ..Limits::default()
        },
    );
    let _held = service.acquire_recognition_permit().unwrap();
    let status = service
        .recognize(request(vec![0; 3], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[tokio::test]
async fn recognize_does_not_use_synthesis_slots() {
    let service = service_with(
        EchoShape,
        Limits {
            max_concurrent_synthesis: 1,
            ..Limits::default()
        },
    );
    let _held = service.acquire_synthesis_permit().unwrap();
    assert!(service.recognize(request(vec![0; 4], 16_000)).await.is_ok());
}

#[cfg(feature = "stt")]
#[tokio::test]
async fn recognize_without_a_configured_model_is_a_failed_precondition() {
    let status = DengjenGrpcService::new()
        .recognize(request(vec![0; 4], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::FailedPrecondition);
}

#[cfg(not(feature = "stt"))]
#[tokio::test]
async fn recognize_in_a_build_without_stt_is_unimplemented() {
    let status = DengjenGrpcService::new()
        .recognize(request(vec![0; 4], 16_000))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::Unimplemented);
}

#[test]
fn recognition_failures_never_expose_detail_in_the_status_message() {
    let status: Status = DengjenGrpcError::from(RecognitionError::Failed).into();
    assert_eq!(status.code(), tonic::Code::Internal);
    assert!(!status.message().contains('/'));
}
