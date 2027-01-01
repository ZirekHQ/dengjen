//! The voice config file.

use dengjen_tts_core::{resolve_within, DengjenError, DengjenResult};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) const MODEL_DIR_FIELD: &str = "phonemizer.model_dir";

/// The audio format of a voice.
#[derive(Deserialize, Clone)]
pub struct AudioConfig {
    pub sample_rate: u32,
}

/// The synthesis parameters that a voice uses unless the caller overrides them.
#[derive(Deserialize, Clone)]
pub struct InferenceConfig {
    pub noise_scale: f32,
    pub length_scale: f32,
    pub noise_scale_w: f32,
}

/// How a voice turns text into phones.
#[derive(Deserialize, PartialEq, Debug, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
#[non_exhaustive]
pub enum PhonemizerConfig {
    Espeak { voice: String },
    Pinyin { model_dir: PathBuf },
}

/// The config file as written. Parse errors show the name of this struct.
#[derive(Deserialize)]
struct RawMeloVoiceConfig {
    audio: AudioConfig,
    phonemizer: PhonemizerConfig,
    phone_id_map: HashMap<String, Vec<i64>>,
    #[serde(default)]
    tone_id_map: HashMap<String, i64>,
    #[serde(default)]
    speaker_id_map: HashMap<String, i64>,
    #[serde(default)]
    default_speaker_id: Option<i64>,
    inference: InferenceConfig,
    model_path: String,
}

/// The settings and files of one MeloTTS voice.
#[derive(Clone)]
pub struct MeloVoiceConfig {
    pub audio: AudioConfig,
    pub phonemizer: PhonemizerConfig,
    pub phone_id_map: HashMap<String, Vec<i64>>,
    pub tone_id_map: HashMap<String, i64>,
    pub speaker_id_map: HashMap<String, i64>,
    pub default_speaker_id: Option<i64>,
    pub inference: InferenceConfig,
    pub model_path: PathBuf,
}

/// Reads the config file at `config_path`. Its paths are relative to the folder of that file.
pub(crate) fn load_config(config_path: &Path) -> DengjenResult<MeloVoiceConfig> {
    confine(read_config(config_path)?, config_path)
}

/// [`load_config`] for the already read contents of the config file at `config_path`.
pub(crate) fn parse_config(config_path: &Path, config: &[u8]) -> DengjenResult<MeloVoiceConfig> {
    confine(parse_raw(config_path, config)?, config_path)
}

fn confine(raw: RawMeloVoiceConfig, config_path: &Path) -> DengjenResult<MeloVoiceConfig> {
    let folder = voice_folder(config_path);
    Ok(MeloVoiceConfig {
        model_path: resolve_within(folder, "model_path", &raw.model_path)?,
        phonemizer: confine_phonemizer(folder, raw.phonemizer)?,
        audio: raw.audio,
        phone_id_map: raw.phone_id_map,
        tone_id_map: raw.tone_id_map,
        speaker_id_map: raw.speaker_id_map,
        default_speaker_id: raw.default_speaker_id,
        inference: raw.inference,
    })
}

/// The folder that must hold every file of the voice.
pub(crate) fn voice_folder(config_path: &Path) -> &Path {
    config_path.parent().unwrap_or(Path::new("."))
}

fn read_config(config_path: &Path) -> DengjenResult<RawMeloVoiceConfig> {
    let json = std::fs::read_to_string(config_path).map_err(|cause| {
        DengjenError::FailedToLoadResource(failure("read", config_path)).with_source(cause)
    })?;
    parse_raw(config_path, json.as_bytes())
}

fn parse_raw(config_path: &Path, config: &[u8]) -> DengjenResult<RawMeloVoiceConfig> {
    serde_json::from_slice(config).map_err(|cause| {
        DengjenError::InvalidConfiguration(failure("parse", config_path)).with_source(cause)
    })
}

fn failure(action: &str, config_path: &Path) -> String {
    format!(
        "Failed to {action} MeloTTS voice config at `{}`",
        config_path.display()
    )
}

fn confine_phonemizer(
    folder: &Path,
    phonemizer: PhonemizerConfig,
) -> DengjenResult<PhonemizerConfig> {
    let PhonemizerConfig::Pinyin { model_dir } = phonemizer else {
        return Ok(phonemizer);
    };
    let relative = model_dir.to_str().ok_or_else(|| {
        DengjenError::InvalidConfiguration(format!("`{MODEL_DIR_FIELD}` is not valid UTF-8"))
    })?;
    let model_dir = resolve_within(folder, MODEL_DIR_FIELD, relative)?;
    Ok(PhonemizerConfig::Pinyin { model_dir })
}
