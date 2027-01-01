//! The voice config file and the choices it makes for a voice.

use crate::synth_config::PiperSynthesisConfig;
use dengjen_phonemizer::{backend_for, Backend};
use dengjen_tts_core::{DengjenError, DengjenResult};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Default)]
pub struct AudioConfig {
    pub sample_rate: u32,
    pub quality: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct ESpeakConfig {
    pub(crate) voice: String,
}

#[derive(Deserialize, Default, Clone)]
pub struct InferenceConfig {
    pub(crate) noise_scale: f32,
    pub(crate) length_scale: f32,
    pub(crate) noise_w: f32,
}

#[derive(Clone, Deserialize, Default)]
pub struct Language {
    pub(crate) code: String,
}

#[derive(Clone, Deserialize, Default)]
pub(crate) struct PiperPlusConfig {
    pub(crate) language_id: Option<i64>,
    pub(crate) language_family: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(try_from = "String")]
#[non_exhaustive]
pub enum PhonemeType {
    #[default]
    Espeak,
    Text,
    Pinyin,
    Hebrew,
    /// eDeng's Kurmanji phonemes, whatever `espeak.voice` says.
    Kurmanji,
    Openjtalk,
    /// eDeng's phonemes for the language that `espeak.voice` names.
    Edeng,
}

const PHONEME_TYPES: &[(&str, PhonemeType)] = &[
    ("espeak", PhonemeType::Espeak),
    ("text", PhonemeType::Text),
    ("pinyin", PhonemeType::Pinyin),
    ("hebrew", PhonemeType::Hebrew),
    ("edeng", PhonemeType::Edeng),
    ("kurmanji", PhonemeType::Kurmanji),
    ("openjtalk", PhonemeType::Openjtalk),
];

impl PhonemeType {
    /// The names that a voice config can use in `phoneme_type`.
    pub fn names() -> impl Iterator<Item = &'static str> {
        PHONEME_TYPES.iter().map(|(name, _)| *name)
    }
}

impl TryFrom<String> for PhonemeType {
    type Error = String;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        PHONEME_TYPES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, phoneme_type)| *phoneme_type)
            .ok_or_else(|| {
                format!("the voice needs the phoneme type `{name}`, which Dengjen does not support")
            })
    }
}

#[derive(Deserialize, Default)]
pub struct ModelConfig {
    pub key: Option<String>,
    pub language: Option<Language>,
    pub audio: AudioConfig,
    #[serde(default)]
    pub num_speakers: u32,
    #[serde(default)]
    pub speaker_id_map: HashMap<String, i64>,
    #[serde(default)]
    pub(crate) language_id_map: HashMap<String, i64>,
    #[serde(default)]
    pub(crate) piper_plus: Option<PiperPlusConfig>,
    pub(crate) streaming: Option<bool>,
    #[serde(default)]
    pub(crate) espeak: ESpeakConfig,
    pub(crate) inference: InferenceConfig,
    pub(crate) phoneme_id_map: HashMap<String, Vec<i64>>,
    pub(crate) phoneme_type: Option<PhonemeType>,
    pub(crate) default_speaker_id: Option<i64>,
    pub(crate) hop_length: Option<usize>,
    #[cfg_attr(not(feature = "hebrew"), allow(dead_code))]
    pub(crate) hebrew_model_path: Option<PathBuf>,
    #[cfg_attr(not(feature = "pinyin"), allow(dead_code))]
    pub(crate) pinyin_model_dir: Option<PathBuf>,
    #[serde(default)]
    pub(crate) kurmanji_use_espeak: bool,
}

impl ModelConfig {
    /// Phoneme type to dispatch on. `ku` espeak voices resolve to `Kurmanji` when
    /// [`Self::language_backend`] picks eDeng for them.
    pub(crate) fn effective_phoneme_type(&self) -> PhonemeType {
        match self.phoneme_type.unwrap_or_default() {
            PhonemeType::Espeak if self.routes_to_kurmanji() => PhonemeType::Kurmanji,
            other => other,
        }
    }

    /// The backend that reads the language `espeak.voice` names: the one this voice pins, or
    /// else `dengjen-phonemizer`'s choice.
    pub(crate) fn language_backend(&self) -> Backend {
        self.pinned_backend()
            .unwrap_or_else(|| backend_for(&self.espeak.voice))
    }

    /// An `edeng` voice pins eDeng. An `espeak` voice for `ku` pins eSpeak NG when it sets
    /// `kurmanji_use_espeak` or when this crate's own `kurmanji` feature is off, even if feature
    /// unification turned on eDeng's Kurmanji pack.
    fn pinned_backend(&self) -> Option<Backend> {
        let ku_on_espeak = self.kurmanji_use_espeak || !cfg!(feature = "kurmanji");
        match self.phoneme_type.unwrap_or_default() {
            PhonemeType::Edeng => Some(Backend::Edeng),
            PhonemeType::Espeak if self.espeak.voice == "ku" && ku_on_espeak => {
                Some(Backend::Espeak)
            }
            _ => None,
        }
    }

    fn routes_to_kurmanji(&self) -> bool {
        self.espeak.voice == "ku" && self.language_backend() == Backend::Edeng
    }

    /// Reads the voice config at `path`.
    ///
    /// # Errors
    ///
    /// [`DengjenError::FailedToLoadResource`] if the file cannot be read or is not a voice config.
    pub(crate) fn load(path: &Path) -> DengjenResult<Self> {
        let file = File::open(path).map_err(|cause| {
            DengjenError::FailedToLoadResource(format!(
                "Failed to load model config: `{}`. Caused by: `{cause}`",
                path.display()
            ))
        })?;
        serde_json::from_reader(BufReader::new(file))
            .map_err(|cause| Self::parse_failure(path, &cause))
    }

    /// Parses `config`, the already read contents of the voice config at `path`.
    pub(crate) fn parse(path: &Path, config: &[u8]) -> DengjenResult<Self> {
        serde_json::from_slice(config).map_err(|cause| Self::parse_failure(path, &cause))
    }

    fn parse_failure(path: &Path, cause: &serde_json::Error) -> DengjenError {
        DengjenError::FailedToLoadResource(format!(
            "Failed to parse model config from file: `{}`. Caused by: `{cause}`",
            path.display()
        ))
    }

    /// The voice's own scales, with no speaker selected.
    pub(crate) fn synthesis_defaults(&self) -> PiperSynthesisConfig {
        PiperSynthesisConfig {
            speaker: None,
            noise_scale: self.inference.noise_scale,
            length_scale: self.inference.length_scale,
            noise_w: self.inference.noise_w,
        }
    }

    pub(crate) fn default_speaker(&self) -> i64 {
        self.default_speaker_id.unwrap_or(0)
    }

    /// The language the network speaks, or 0 when the config selects none.
    pub(crate) fn language_id(&self) -> i64 {
        self.matched_language_id().unwrap_or(0)
    }

    /// Rejects a voice whose `language_id_map` offers several languages but selects none of them.
    pub(crate) fn require_language_id(&self) -> DengjenResult<()> {
        if self.language_id_map.len() > 1 && self.matched_language_id().is_none() {
            return Err(DengjenError::InvalidConfiguration(
                "Voice config selects no entry of its `language_id_map`; set `piper_plus.language_id`"
                    .to_string(),
            ));
        }
        Ok(())
    }

    fn matched_language_id(&self) -> Option<i64> {
        let piper_plus = self.piper_plus.as_ref();
        let family = piper_plus.and_then(|plus| plus.language_family.as_deref());
        let code = self
            .language
            .as_ref()
            .map(|language| language.code.as_str());
        let prefix = code
            .and_then(|code| code.split_once(['_', '-']))
            .map(|(prefix, _)| prefix);
        piper_plus.and_then(|plus| plus.language_id).or_else(|| {
            [family, code, prefix]
                .into_iter()
                .flatten()
                .find_map(|key| self.language_id_map.get(key).copied())
        })
    }

    pub(crate) fn language_code(&self) -> &str {
        self.language
            .as_ref()
            .map_or(&self.espeak.voice, |language| &language.code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_CONFIG_JSON: &str = r#"{
        "key": null,
        "language": null,
        "audio": {"sample_rate": 22050, "quality": null},
        "num_speakers": 1,
        "speaker_id_map": {},
        "streaming": false,
        "espeak": {"voice": "en-us"},
        "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
        "num_symbols": 256,
        "phoneme_map": {},
        "phoneme_id_map": {"^": [1], "$": [2], "_": [3], "a": [4], "aɪ": [5]}
    }"#;

    #[test]
    fn model_config_parses_multi_char_phoneme_cluster_keys() {
        let config: ModelConfig = serde_json::from_str(BASE_CONFIG_JSON).unwrap();
        assert_eq!(config.phoneme_id_map.get("aɪ"), Some(&vec![5]));
    }

    #[test]
    fn model_config_parses_a_minimal_manifest_without_espeak_or_symbol_count() {
        let json = r#"{
            "audio": {"sample_rate": 22050, "quality": null},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "phoneme_id_map": {"^": [1], "$": [2], "_": [3], "a": [4]},
            "phoneme_type": "text"
        }"#;
        let config: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.phoneme_type, Some(PhonemeType::Text));
        assert_eq!(config.num_speakers, 0);
        assert!(config.speaker_id_map.is_empty());
        assert_eq!(config.espeak.voice, "");
    }

    #[test]
    fn model_config_ignores_the_values_of_keys_it_does_not_read() {
        let json = r#"{
            "audio": {"sample_rate": 22050, "quality": null},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "phoneme_id_map": {"^": [1], "$": [2], "_": [3]},
            "language": {"code": "en", "family": 1, "region": 2, "name_native": 3, "name_english": 4},
            "num_symbols": "abc",
            "phoneme_map": "abc"
        }"#;
        let config: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(
            config.language.map(|language| language.code),
            Some("en".into())
        );
    }

    #[test]
    fn model_config_defaults_phoneme_type_default_speaker_id_and_hop_length_when_absent() {
        let config: ModelConfig = serde_json::from_str(BASE_CONFIG_JSON).unwrap();
        assert_eq!(config.phoneme_type, None);
        assert_eq!(config.default_speaker_id, None);
        assert_eq!(config.hop_length, None);
        assert_eq!(config.hebrew_model_path, None);
        assert_eq!(config.pinyin_model_dir, None);
    }

    #[test]
    fn model_config_parses_phoneme_type_default_speaker_id_and_hop_length_when_present() {
        let json = r#"{
            "key": null,
            "language": null,
            "audio": {"sample_rate": 22050, "quality": null},
            "num_speakers": 2,
            "speaker_id_map": {},
            "streaming": false,
            "espeak": {"voice": "en-us"},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "num_symbols": 256,
            "phoneme_map": {},
            "phoneme_id_map": {"^": [1], "$": [2], "_": [3]},
            "phoneme_type": "hebrew",
            "default_speaker_id": 3,
            "hop_length": 512
        }"#;
        let config: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.phoneme_type, Some(PhonemeType::Hebrew));
        assert_eq!(config.default_speaker_id, Some(3));
        assert_eq!(config.hop_length, Some(512));
    }

    fn ku_config(extra: &str) -> ModelConfig {
        let json = BASE_CONFIG_JSON.replace(r#""en-us""#, r#""ku""#).replacen(
            '{',
            &format!("{{{extra}"),
            1,
        );
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn model_config_parses_an_explicit_kurmanji_phoneme_type() {
        let config = ku_config(r#""phoneme_type": "kurmanji","#);
        assert_eq!(config.effective_phoneme_type(), PhonemeType::Kurmanji);
    }

    #[test]
    #[cfg(feature = "kurmanji")]
    fn ku_espeak_voice_routes_to_kurmanji_when_the_feature_is_enabled() {
        assert_eq!(
            ku_config("").effective_phoneme_type(),
            PhonemeType::Kurmanji
        );
    }

    #[test]
    #[cfg(feature = "kurmanji")]
    fn kurmanji_use_espeak_keeps_the_espeak_backend() {
        let config = ku_config(r#""kurmanji_use_espeak": true,"#);
        assert_eq!(config.effective_phoneme_type(), PhonemeType::Espeak);
    }

    #[test]
    #[cfg(not(feature = "kurmanji"))]
    fn ku_espeak_voice_stays_on_espeak_without_the_feature() {
        assert_eq!(ku_config("").effective_phoneme_type(), PhonemeType::Espeak);
    }

    #[test]
    fn non_ku_espeak_voices_never_route_to_kurmanji() {
        let config: ModelConfig = serde_json::from_str(BASE_CONFIG_JSON).unwrap();
        assert_eq!(config.effective_phoneme_type(), PhonemeType::Espeak);
    }

    #[test]
    fn model_config_parses_hebrew_model_path_when_present() {
        let json = r#"{
            "key": null,
            "language": null,
            "audio": {"sample_rate": 22050, "quality": null},
            "num_speakers": 1,
            "speaker_id_map": {},
            "streaming": false,
            "espeak": {"voice": "en-us"},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "num_symbols": 256,
            "phoneme_map": {},
            "phoneme_id_map": {"^": [1], "$": [2], "_": [3]},
            "hebrew_model_path": "/models/nakdimon.onnx"
        }"#;
        let config: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(
            config.hebrew_model_path,
            Some(PathBuf::from("/models/nakdimon.onnx"))
        );
    }

    #[test]
    fn model_config_parses_pinyin_model_dir_when_present() {
        let json = r#"{
            "key": null,
            "language": null,
            "audio": {"sample_rate": 22050, "quality": null},
            "num_speakers": 1,
            "speaker_id_map": {},
            "streaming": false,
            "espeak": {"voice": "en-us"},
            "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
            "num_symbols": 256,
            "phoneme_map": {},
            "phoneme_id_map": {"^": [1], "$": [2], "_": [3]},
            "pinyin_model_dir": "/models/g2pw"
        }"#;
        let config: ModelConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.pinyin_model_dir, Some(PathBuf::from("/models/g2pw")));
    }

    #[test]
    fn resolve_default_speaker_id_uses_configured_value() {
        let config = ModelConfig {
            default_speaker_id: Some(7),
            ..Default::default()
        };
        assert_eq!(config.default_speaker(), 7);
    }

    #[test]
    fn resolve_default_speaker_id_falls_back_to_zero_when_unset() {
        let config = ModelConfig {
            default_speaker_id: None,
            ..Default::default()
        };
        assert_eq!(config.default_speaker(), 0);
    }

    #[test]
    fn model_config_parses_openjtalk_and_resolves_piper_plus_language_ids() {
        let stamped: ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_id_map": {"^": [1], "$": [2], "_": [0]},
                "phoneme_type": "openjtalk",
                "language": {"code": "fr_FR", "family": "fr"},
                "language_id_map": {"ja": 0, "en": 1, "fr": 4},
                "piper_plus": {"language_id": 4, "language_family": "fr"}
            }"#,
        )
        .unwrap();
        assert_eq!(stamped.effective_phoneme_type(), PhonemeType::Openjtalk);
        assert_eq!(stamped.language_id(), 4);

        let from_map: ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_id_map": {"^": [1], "$": [2], "_": [0]},
                "language": {"code": "es_ES"},
                "language_id_map": {"ja": 0, "es": 3}
            }"#,
        )
        .unwrap();
        assert_eq!(from_map.language_id(), 3);
        assert_eq!(ModelConfig::default().language_id(), 0);
    }

    #[test]
    fn an_unmatched_language_is_an_error_only_when_the_map_offers_a_choice() {
        let with_map = |entries: &[(&str, i64)]| ModelConfig {
            language_id_map: entries
                .iter()
                .map(|&(code, id)| (code.to_string(), id))
                .collect(),
            ..Default::default()
        };
        assert!(with_map(&[]).require_language_id().is_ok());
        assert!(with_map(&[("ja", 0)]).require_language_id().is_ok());
        assert!(matches!(
            with_map(&[("ja", 0), ("en", 1)]).require_language_id(),
            Err(DengjenError::InvalidConfiguration(message)) if message.contains("language_id_map")
        ));
    }

    #[test]
    fn load_model_config_errors_when_file_does_not_exist() {
        let path = std::path::Path::new("/nonexistent-piper-config-xyz.json");
        let result = ModelConfig::load(path);
        assert!(matches!(result, Err(DengjenError::FailedToLoadResource(_))));
    }

    #[test]
    fn load_model_config_errors_on_malformed_json() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "dengjen-piper-test-malformed-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, b"{ not valid json").unwrap();
        let result = ModelConfig::load(&path);
        std::fs::remove_file(&path).ok();
        assert!(matches!(result, Err(DengjenError::FailedToLoadResource(_))));
    }
}
