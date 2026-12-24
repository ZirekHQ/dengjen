//! Test-only access to service internals, behind the `test-support` feature.

use crate::error::GrpcResult;
use crate::grpc::VoiceDescriptor;
use crate::service::DengjenGrpcService;
use dengjen_tts_core::DengjenModel;
use std::sync::Arc;

/// Registers `model` under `key` as `LoadVoice` would, skipping the config file and voice roots.
pub fn register_model(
    service: &DengjenGrpcService,
    key: &str,
    model: Arc<dyn DengjenModel + Send + Sync>,
) -> GrpcResult<VoiceDescriptor> {
    service.register(key.to_owned(), model)
}
