//! The voice-manager RPCs: catalogue, installed voices, install and removal.

use crate::grpc;
use crate::service::DengjenGrpcService;
use crate::voices;
use std::pin::Pin;
use tokio_stream::{Stream, StreamExt};
use tonic::Status;

pub(crate) type InstallStream =
    Pin<Box<dyn Stream<Item = Result<grpc::InstallProgress, Status>> + Send>>;

impl DengjenGrpcService {
    /// Reports the voice count, saturated at `u32::MAX`.
    pub(crate) async fn refresh_catalogue(&self) -> Result<grpc::CatalogueInfo, Status> {
        let count = voices::fetch_catalogue(self.voice_store()?).await?;
        Ok(grpc::CatalogueInfo {
            voice_count: u32::try_from(count).unwrap_or(u32::MAX),
        })
    }

    /// A blank language lists every voice.
    pub(crate) async fn catalogue(
        &self,
        language: Option<String>,
    ) -> Result<grpc::VoiceList, Status> {
        let language = language.filter(|language| !language.trim().is_empty());
        let found = voices::list_voices(self.voice_store()?, language).await?;
        Ok(grpc::VoiceList {
            voices: found.into_iter().map(catalogue_voice).collect(),
        })
    }

    pub(crate) async fn installed(&self) -> Result<grpc::InstalledVoiceList, Status> {
        let inventory = voices::inventory(self.voice_store()?).await?;
        Ok(grpc::InstalledVoiceList {
            voices: inventory
                .installed
                .into_iter()
                .map(installed_voice)
                .collect(),
            damaged: inventory.damaged,
        })
    }

    /// Takes an install slot before streaming progress.
    pub(crate) fn install(&self, key: String) -> Result<InstallStream, Status> {
        let store = self.voice_store()?;
        let permit = self.admission.install_permit()?;
        let max_bytes = self.admission.limits().max_voice_bytes;
        let progress = voices::install_voice(store, key, permit, max_bytes).map(|update| {
            update.map(|progress| grpc::InstallProgress {
                done_bytes: progress.done,
                total_bytes: progress.total,
            })
        });
        Ok(Box::pin(progress))
    }

    pub(crate) async fn remove(&self, key: String) -> Result<grpc::Empty, Status> {
        voices::remove_voice(self.voice_store()?, key).await?;
        Ok(grpc::Empty {})
    }
}

fn catalogue_voice(voice: dengjen_voices::Voice) -> grpc::CatalogueVoice {
    grpc::CatalogueVoice {
        total_bytes: voice.total_bytes(),
        key: voice.key,
        name: voice.name,
        language_code: voice.language.code,
        language_family: voice.language.family,
        quality: voice.quality,
        num_speakers: voice.num_speakers,
    }
}

fn installed_voice(voice: dengjen_voices::InstalledVoice) -> grpc::InstalledVoiceInfo {
    grpc::InstalledVoiceInfo {
        key: voice.key,
        model_type: voice.model_type,
        name: voice.name,
        language: voice.language,
        description: voice.description,
    }
}
