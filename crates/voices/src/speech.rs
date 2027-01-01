//! The built-in speech recognition catalogue (RULE-206): each model is one `.tar.bz2` holding
//! [`dengjen_stt::MODEL_FILE`] and [`dengjen_stt::TOKENS_FILE`].

use crate::catalogue::{check_keys, Catalogue, Language, Voice, VoiceFile};
use crate::digest::Digest;
use crate::error::VoiceResult;
use crate::validate::{file_name, validate_key};
use dengjen_stt::catalogue::{ModelEntry, CATALOGUE};
use dengjen_stt::{MODEL_FILE, TOKENS_FILE};
use std::collections::BTreeMap;

/// The model type directory speech recognition models install into.
pub const STT_MODEL_TYPE: &str = "stt";
/// The base URL the built-in speech models download from.
pub const STT_FILES_BASE_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models";

/// A file a voice's archive must unpack to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Member {
    pub(crate) name: &'static str,
    pub(crate) digest: Digest,
}

/// The files a voice's single archive must unpack to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Packed {
    pub(crate) members: [Member; 2],
}

fn member(name: &'static str, sha256: &str) -> Member {
    Member {
        name,
        digest: Digest::Sha256(sha256.to_owned()),
    }
}

fn packed(entry: &ModelEntry) -> Packed {
    Packed {
        members: [
            member(MODEL_FILE, entry.model_sha256),
            member(TOKENS_FILE, entry.tokens_sha256),
        ],
    }
}

fn multilingual() -> Language {
    Language {
        code: "mul".to_owned(),
        family: "mul".to_owned(),
        name_english: "Multiple languages".to_owned(),
        name_native: String::new(),
        country_english: String::new(),
    }
}

fn archive_file(entry: &ModelEntry) -> VoiceResult<VoiceFile> {
    let name = entry.archive_url.rsplit('/').next().unwrap_or_default();
    Ok(VoiceFile {
        path: file_name(name)?.to_owned(),
        size: entry.archive_bytes,
        digest: Digest::Sha256(entry.archive_sha256.to_owned()),
    })
}

fn voice(entry: &ModelEntry) -> VoiceResult<Voice> {
    Ok(Voice {
        files: vec![archive_file(entry)?],
        key: validate_key(entry.id)?.to_owned(),
        name: entry.id.to_owned(),
        language: multilingual(),
        quality: entry.parameters.to_owned(),
        num_speakers: 0,
        phoneme_type: None,
    })
}

impl Catalogue {
    /// A catalogue of speech recognition models. Each voice's one file is the entry's archive,
    /// resolved against the manager's files base URL by its file name.
    pub fn speech_models(entries: &[ModelEntry]) -> VoiceResult<Self> {
        let voices: BTreeMap<String, Voice> = entries
            .iter()
            .map(|entry| voice(entry).map(|voice| (voice.key.clone(), voice)))
            .collect::<VoiceResult<_>>()?;
        check_keys(&voices)?;
        let packed = entries
            .iter()
            .map(|entry| (entry.id.to_owned(), packed(entry)))
            .collect();
        Ok(Self { voices, packed })
    }
}

pub(crate) fn built_in() -> VoiceResult<Catalogue> {
    Catalogue::speech_models(CATALOGUE)
}
