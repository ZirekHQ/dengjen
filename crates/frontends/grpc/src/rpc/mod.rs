//! The `DengjenGrpc` service trait, delegating each RPC to its area module.

mod catalogue;
mod loading;
mod recognition;
mod synthesis;

use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::grpc::dengjen_grpc_server::DengjenGrpc;
use crate::options;
use crate::service::DengjenGrpcService;
use dengjen_tts_core::DengjenError;
use std::path::PathBuf;
use tonic::{Request, Response, Status};

/// Runs `work` on the blocking pool; a task that panics becomes an engine error.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> GrpcResult<T> + Send + 'static,
) -> GrpcResult<T> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        GrpcError::Engine(DengjenError::OperationError(format!(
            "Blocking task failed: {error}"
        )))
    })?
}

#[cfg(feature = "espeak")]
fn espeak_ng_version() -> String {
    dengjen_espeak_phonemizer::library_version().unwrap_or_default()
}

#[cfg(not(feature = "espeak"))]
fn espeak_ng_version() -> String {
    String::new()
}

fn reply<T>(result: Result<T, impl Into<Status>>) -> Result<Response<T>, Status> {
    result.map(Response::new).map_err(Into::into)
}

#[tonic::async_trait]
impl DengjenGrpc for DengjenGrpcService {
    async fn get_dengjen_version(
        &self,
        _request: Request<grpc::Empty>,
    ) -> Result<Response<grpc::Version>, Status> {
        Ok(Response::new(grpc::Version {
            version: env!("CARGO_PKG_VERSION").into(),
            espeak_ng_version: espeak_ng_version(),
        }))
    }

    async fn load_voice(
        &self,
        request: Request<grpc::VoiceConfigLocation>,
    ) -> Result<Response<grpc::VoiceDescriptor>, Status> {
        reply(self.load(PathBuf::from(request.into_inner().path)).await)
    }

    async fn get_voice_info(
        &self,
        request: Request<grpc::VoiceRef>,
    ) -> Result<Response<grpc::VoiceDescriptor>, Status> {
        reply(self.descriptor_of(&request.into_inner().voice_key))
    }

    async fn get_synthesis_options(
        &self,
        request: Request<grpc::VoiceRef>,
    ) -> Result<Response<grpc::SynthesisSettings>, Status> {
        let voice = self.voice(&request.into_inner().voice_key)?;
        reply(options::current_settings(voice.as_ref()))
    }

    async fn set_synthesis_options(
        &self,
        request: Request<grpc::VoiceSynthesisSettings>,
    ) -> Result<Response<grpc::SynthesisSettings>, Status> {
        let request = request.into_inner();
        let requested = request
            .synthesis_options
            .ok_or_else(|| Status::invalid_argument("No synthesis options provided"))?;
        let voice = self.voice(&request.voice_key)?;
        reply(options::apply_settings(voice.as_ref(), requested))
    }

    type SynthesizeUtteranceStream = synthesis::AudioStream<grpc::SynthesisChunk>;
    async fn synthesize_utterance(
        &self,
        request: Request<grpc::SynthesisRequest>,
    ) -> Result<Response<Self::SynthesizeUtteranceStream>, Status> {
        reply(self.synthesize(request.into_inner()))
    }

    type SynthesizeUtteranceRealtimeStream = synthesis::AudioStream<grpc::RealtimeAudioChunk>;
    async fn synthesize_utterance_realtime(
        &self,
        request: Request<grpc::SynthesisRequest>,
    ) -> Result<Response<Self::SynthesizeUtteranceRealtimeStream>, Status> {
        reply(self.synthesize_realtime(request.into_inner()))
    }

    async fn recognize(
        &self,
        request: Request<grpc::RecognizeRequest>,
    ) -> Result<Response<grpc::RecognizeResponse>, Status> {
        reply(self.transcribe(request.into_inner()).await)
    }

    async fn fetch_catalogue(
        &self,
        _request: Request<grpc::Empty>,
    ) -> Result<Response<grpc::CatalogueInfo>, Status> {
        reply(self.refresh_catalogue().await)
    }

    async fn list_voices(
        &self,
        request: Request<grpc::ListVoicesRequest>,
    ) -> Result<Response<grpc::VoiceList>, Status> {
        reply(self.catalogue(request.into_inner().language).await)
    }

    async fn list_installed_voices(
        &self,
        _request: Request<grpc::Empty>,
    ) -> Result<Response<grpc::InstalledVoiceList>, Status> {
        reply(self.installed().await)
    }

    type InstallVoiceStream = catalogue::InstallStream;
    async fn install_voice(
        &self,
        request: Request<grpc::InstallVoiceRequest>,
    ) -> Result<Response<Self::InstallVoiceStream>, Status> {
        reply(self.install(request.into_inner().key))
    }

    async fn remove_voice(
        &self,
        request: Request<grpc::RemoveVoiceRequest>,
    ) -> Result<Response<grpc::Empty>, Status> {
        reply(self.remove(request.into_inner().key).await)
    }
}
