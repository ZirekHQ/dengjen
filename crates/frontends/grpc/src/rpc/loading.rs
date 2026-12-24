//! `LoadVoice`: path vetting, one load per voice key, and load errors without internal detail.

use super::run_blocking;
use crate::error::{GrpcError, GrpcResult};
use crate::grpc;
use crate::log_text::escaped;
use crate::service::{voice_key_of, DengjenGrpcService};
use crate::voice_roots::{vetted_config, VoiceRoots};
use dengjen_voice_loader::load_voice;
use std::path::{Path, PathBuf};

impl DengjenGrpcService {
    /// Loads the voice at `config_path`, or returns the already loaded one with the same key.
    pub(crate) async fn load(&self, config_path: PathBuf) -> GrpcResult<grpc::VoiceDescriptor> {
        let (voice_key, vetted_path) = {
            let (path, roots) = (config_path.clone(), self.voice_roots.clone());
            run_blocking(move || resolve_voice(&roots, &path))
                .await
                .map_err(|error| hide_load_detail(&config_path, error))?
        };
        if let Some(descriptor) = self.loaded_descriptor(&voice_key) {
            return descriptor;
        }
        let permit = self.admission.synthesis_permit()?;
        let model = run_blocking(move || {
            let _permit = permit;
            Ok(load_voice(&vetted_path)?)
        })
        .await
        .map_err(|error| hide_load_detail(&config_path, error))?;
        log::info!(
            "Loaded Vits voice from: `{}`. Voice key: {voice_key}",
            escaped(config_path.display())
        );
        self.register(voice_key, model)
    }
}

/// Returns the voice key and the vetted canonical path. Callers load the vetted path, not
/// `config_path`.
fn resolve_voice(roots: &VoiceRoots, config_path: &Path) -> GrpcResult<(String, PathBuf)> {
    let canonical = vetted_config(config_path, roots).map_err(|reason| {
        GrpcError::VoiceNotFound(format!(
            "Config file `{}` was refused: {reason}",
            config_path.display()
        ))
    })?;
    Ok((voice_key_of(&canonical), canonical))
}

/// Logs the cause. A missing, refused, unreadable, invalid or failing config becomes one fixed
/// `NOT_FOUND`; other errors, such as a full server, pass through.
fn hide_load_detail(config_path: &Path, error: GrpcError) -> GrpcError {
    log::warn!(
        "LoadVoice failed for `{}`: {}",
        escaped(config_path.display()),
        escaped(&error)
    );
    match error {
        GrpcError::VoiceNotFound(_) | GrpcError::Engine(_) => {
            GrpcError::VoiceNotFound("The voice could not be loaded".to_owned())
        }
        other => other,
    }
}
