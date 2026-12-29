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
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum PhonemeType {
    #[default]
    Espeak,
    Text,
    Pinyin,
    Hebrew,
    Kurmanji,
    Openjtalk,
    Multilingual,
}

/// Canonical 6-language Piper-Plus `multilingual` language family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MultilingualLanguage {
    Ja,
    En,
    Zh,
    Es,
    Fr,
    Pt,
}

impl MultilingualLanguage {
    pub(crate) const ALL: [Self; 6] = [Self::Ja, Self::En, Self::Zh, Self::Es, Self::Fr, Self::Pt];

    pub(crate) fn as_code(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
            Self::Zh => "zh",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::Pt => "pt",
        }
    }

    pub(super) fn parse_prefix(prefix: &str) -> Option<Self> {
        match prefix.to_ascii_lowercase().as_str() {
            "ja" => Some(Self::Ja),
            "en" => Some(Self::En),
            "zh" | "cmn" => Some(Self::Zh),
            "es" => Some(Self::Es),
            "fr" => Some(Self::Fr),
            "pt" => Some(Self::Pt),
            _ => None,
        }
    }

    pub(crate) fn from_tag(tag: &str) -> Option<Self> {
        let trimmed = tag.trim();
        let mut parts = trimmed.split(['_', '-']);
        let first = Self::parse_prefix(parts.next()?)?;
        if parts.any(|sub| Self::parse_prefix(sub).is_some_and(|other| other != first)) {
            return None;
        }
        Some(first)
    }

    pub(crate) fn is_latin(self) -> bool {
        matches!(self, Self::En | Self::Es | Self::Fr | Self::Pt)
    }

    /// Language code passed to [`dengjen_phonemizer::text_to_phonemes`] for Latin segments.
    pub(crate) fn phonemizer_language(self) -> Option<&'static str> {
        match self {
            Self::En => Some("en-US"),
            Self::Es => Some("es"),
            Self::Fr => Some("fr"),
            Self::Pt => Some("pt-BR"),
            Self::Ja | Self::Zh => None,
        }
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
    /// [`Self::espeak_backend`] picks eDeng for them.
    pub(crate) fn effective_phoneme_type(&self) -> PhonemeType {
        match self.phoneme_type.unwrap_or_default() {
            PhonemeType::Espeak if self.routes_to_kurmanji() => PhonemeType::Kurmanji,
            other => other,
        }
    }

    /// The backend for an `espeak` voice: `dengjen-phonemizer`'s choice, except that a `ku`
    /// voice stays on eSpeak NG when it sets `kurmanji_use_espeak` or when this crate's own
    /// `kurmanji` feature is off, even if feature unification turned on eDeng's Kurmanji pack.
    pub(crate) fn espeak_backend(&self) -> Backend {
        let voice = self.espeak.voice.as_str();
        match backend_for(voice) {
            Backend::Edeng
                if voice == "ku" && (self.kurmanji_use_espeak || !cfg!(feature = "kurmanji")) =>
            {
                Backend::Espeak
            }
            other => other,
        }
    }

    fn routes_to_kurmanji(&self) -> bool {
        self.espeak.voice == "ku" && self.espeak_backend() == Backend::Edeng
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
        serde_json::from_reader(BufReader::new(file)).map_err(|cause| {
            DengjenError::FailedToLoadResource(format!(
                "Failed to parse model config from file: `{}`. Caused by: `{cause}`",
                path.display()
            ))
        })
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
        if self.effective_phoneme_type() == PhonemeType::Multilingual {
            return self
                .multilingual_selection()
                .ok()
                .and_then(|(_, lid)| lid)
                .unwrap_or(0);
        }
        self.matched_language_id().unwrap_or(0)
    }

    /// Rejects a voice whose `language_id_map` offers several languages but selects none of them.
    pub(crate) fn require_language_id(&self) -> DengjenResult<()> {
        if self.effective_phoneme_type() == PhonemeType::Multilingual {
            let (_, lid) = self.multilingual_selection()?;
            if !self.language_id_map.is_empty() && lid.is_none() {
                return Err(DengjenError::InvalidConfiguration(
                    "Voice config selects no entry of its `language_id_map`; set `piper_plus.language_id`"
                        .to_string(),
                ));
            }
            return Ok(());
        }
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
        if let Some(language) = &self.language {
            return &language.code;
        }
        if self.espeak.voice.is_empty()
            && self.effective_phoneme_type() == PhonemeType::Multilingual
        {
            if let Ok((lang, _)) = self.multilingual_selection() {
                return lang.as_code();
            }
        }
        &self.espeak.voice
    }

    /// Resolves a consistent `(MultilingualLanguage, Option<lid>)` pair for a `Multilingual` voice.
    pub(crate) fn multilingual_selection(
        &self,
    ) -> DengjenResult<(MultilingualLanguage, Option<i64>)> {
        let family_lang = self.multilingual_family_language()?;
        let explicit_id = self.piper_plus.as_ref().and_then(|plus| plus.language_id);
        let fallback_code = self
            .language
            .as_ref()
            .map(|lang| lang.code.as_str())
            .filter(|code| !code.trim().is_empty());

        if let Some(id) = explicit_id {
            return self.resolve_explicit_multilingual_id(id, family_lang, fallback_code);
        }
        if let Some(lang) =
            family_lang.or_else(|| fallback_code.and_then(MultilingualLanguage::from_tag))
        {
            if self.language_id_map.is_empty() {
                return Ok((lang, None));
            }
            let lid = lookup_multilingual_map_id(&self.language_id_map, lang).ok_or_else(|| {
                DengjenError::InvalidConfiguration(format!(
                    "Selected multilingual language `{}` is not present in `language_id_map`",
                    lang.as_code()
                ))
            })?;
            return Ok((lang, Some(lid)));
        }
        if self.language_id_map.len() == 1 {
            if let Some((tag, &id)) = self.language_id_map.iter().next() {
                return Ok((
                    parse_required_language_tag(tag, "language_id_map")?,
                    Some(id),
                ));
            }
        }
        if let Some(code) = fallback_code.filter(|s| !is_composite_language_tag(s)) {
            return Err(DengjenError::InvalidConfiguration(format!(
                "Unsupported Piper-Plus multilingual language `{code}` in `language.code`; expected one of `ja`, `en`, `zh`, `es`, `fr`, `pt`"
            )));
        }
        Err(DengjenError::InvalidConfiguration(
            "Multilingual Piper-Plus voice config selects no language; set `piper_plus.language_family`, `piper_plus.language_id`, or `language.code`"
                .to_string(),
        ))
    }

    fn resolve_explicit_multilingual_id(
        &self,
        id: i64,
        family_lang: Option<MultilingualLanguage>,
        fallback_code: Option<&str>,
    ) -> DengjenResult<(MultilingualLanguage, Option<i64>)> {
        if !self.language_id_map.is_empty() {
            let Some(id_tag) = language_tag_for_id(&self.language_id_map, id) else {
                return Err(DengjenError::InvalidConfiguration(format!(
                    "Configured `piper_plus.language_id` ({id}) is not present in `language_id_map`"
                )));
            };
            let id_lang = parse_required_language_tag(id_tag, "language_id_map")?;
            if let Some(fl) = family_lang.filter(|&fl| fl != id_lang) {
                return Err(DengjenError::InvalidConfiguration(format!(
                    "Configured `piper_plus.language_id` ({id}, `{}`) conflicts with `piper_plus.language_family` (`{}`)",
                    id_lang.as_code(),
                    fl.as_code()
                )));
            }
            return Ok((id_lang, Some(id)));
        }
        if let Some(lang) =
            family_lang.or_else(|| fallback_code.and_then(MultilingualLanguage::from_tag))
        {
            return Ok((lang, Some(id)));
        }
        if let Some(code) = fallback_code.filter(|s| !is_composite_language_tag(s)) {
            return Err(DengjenError::InvalidConfiguration(format!(
                "Unsupported Piper-Plus multilingual language `{code}` in `language.code`; expected one of `ja`, `en`, `zh`, `es`, `fr`, `pt`"
            )));
        }
        Err(DengjenError::InvalidConfiguration(
            "Multilingual Piper-Plus voice config sets `piper_plus.language_id` without `language_id_map`, `piper_plus.language_family`, or a single-language `language.code`"
                .to_string(),
        ))
    }

    fn multilingual_family_language(&self) -> DengjenResult<Option<MultilingualLanguage>> {
        let Some(family) = self
            .piper_plus
            .as_ref()
            .and_then(|plus| plus.language_family.as_deref())
            .filter(|s| !s.trim().is_empty())
        else {
            return Ok(None);
        };
        parse_required_language_tag(family, "piper_plus.language_family").map(Some)
    }

    /// Returns `(primary, available)` languages that a `PhonemeType::Multilingual` voice can route to.
    pub(crate) fn multilingual_available_languages(
        &self,
    ) -> DengjenResult<(MultilingualLanguage, Vec<MultilingualLanguage>)> {
        let (primary, _) = self.multilingual_selection()?;
        let mut available: Vec<MultilingualLanguage> = MultilingualLanguage::ALL
            .into_iter()
            .filter(|&lang| {
                lang == primary
                    || self
                        .language_id_map
                        .keys()
                        .any(|tag| MultilingualLanguage::from_tag(tag) == Some(lang))
            })
            .collect();
        if available.is_empty() {
            available.push(primary);
        }
        Ok((primary, available))
    }
}

fn is_composite_language_tag(tag: &str) -> bool {
    let mut langs = tag
        .trim()
        .split(['_', '-'])
        .filter_map(MultilingualLanguage::parse_prefix);
    let Some(first) = langs.next() else {
        return false;
    };
    langs.any(|other| other != first)
}

fn lookup_multilingual_map_id(
    map: &HashMap<String, i64>,
    target: MultilingualLanguage,
) -> Option<i64> {
    if let Some(&id) = map.get(target.as_code()) {
        return Some(id);
    }
    map.iter()
        .filter(|(tag, _)| MultilingualLanguage::from_tag(tag) == Some(target))
        .min_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, &id)| id)
}

fn language_tag_for_id(language_id_map: &HashMap<String, i64>, target_id: i64) -> Option<&str> {
    language_id_map
        .iter()
        .filter(|(_, &id)| id == target_id)
        .map(|(tag, _)| tag.as_str())
        .min()
}

fn parse_required_language_tag(tag: &str, field: &str) -> DengjenResult<MultilingualLanguage> {
    MultilingualLanguage::from_tag(tag).ok_or_else(|| {
        DengjenError::InvalidConfiguration(format!(
            "Unsupported Piper-Plus multilingual language `{tag}` in `{field}`; expected one of `ja`, `en`, `zh`, `es`, `fr`, `pt`"
        ))
    })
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

    #[test]
    fn multilingual_language_selection_validates_id_family_composite_code_and_conflicts() {
        let parse = |json: &str| serde_json::from_str::<ModelConfig>(json).unwrap();

        let by_id = parse(
            r#"{
                "audio": {"sample_rate": 22050},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language": {"code": "ja-en-zh-es-fr-pt"},
                "language_id_map": {"ja": 0, "en": 1, "zh": 2, "es": 3, "fr": 4, "pt": 5},
                "piper_plus": {"language_id": 5},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        );
        assert_eq!(
            by_id.multilingual_selection().unwrap(),
            (MultilingualLanguage::Pt, Some(5))
        );
        assert_eq!(by_id.language_id(), 5);
        assert!(by_id.require_language_id().is_ok());

        // Composite `language.code` without `piper_plus.language_id` or `language_family` is rejected.
        let ambiguous_composite = parse(
            r#"{
                "audio": {"sample_rate": 22050},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language": {"code": "ja-en-zh-es-fr-pt"},
                "language_id_map": {"ja": 0, "en": 1, "zh": 2, "es": 3, "fr": 4, "pt": 5},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        );
        assert!(matches!(
            ambiguous_composite.require_language_id(),
            Err(DengjenError::InvalidConfiguration(_))
        ));

        // Conflicting `piper_plus.language_id` and `piper_plus.language_family` is rejected.
        let conflict = parse(
            r#"{
                "audio": {"sample_rate": 22050},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language_id_map": {"ja": 0, "en": 1},
                "piper_plus": {"language_id": 0, "language_family": "en"},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        );
        assert!(matches!(
            conflict.require_language_id(),
            Err(DengjenError::InvalidConfiguration(msg)) if msg.contains("conflicts")
        ));

        // Unsupported language tag in `language.code` is rejected.
        let unsupported = parse(
            r#"{
                "audio": {"sample_rate": 22050},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language": {"code": "ko_KR"},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        );
        assert!(matches!(
            unsupported.multilingual_selection(),
            Err(DengjenError::InvalidConfiguration(msg)) if msg.contains("ko_KR")
        ));
    }
}
