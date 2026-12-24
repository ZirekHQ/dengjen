//! `Recognize`: transcribes 16-bit PCM when a recognizer is configured.

use super::run_blocking;
use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::recognition::pcm_s16le_to_f32;
use crate::service::DengjenGrpcService;

impl DengjenGrpcService {
    pub(crate) async fn transcribe(
        &self,
        request: grpc::RecognizeRequest,
    ) -> GrpcResult<grpc::RecognizeResponse> {
        let transcriber = self.transcriber()?;
        let sample_rate = i32::try_from(request.sample_rate)
            .map_err(|_| GrpcError::InvalidArgument("Sample rate is out of range".to_owned()))?;
        let permit = self.admission.recognition_permit()?;
        let text = run_blocking(move || {
            let _permit = permit;
            let samples = pcm_s16le_to_f32(&request.pcm_s16le)?;
            Ok(transcriber.transcribe(&samples, sample_rate)?)
        })
        .await?;
        Ok(grpc::RecognizeResponse { text })
    }
}
