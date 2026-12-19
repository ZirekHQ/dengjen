use crate::synth_config::PiperSynthesisConfig;
use dengjen_phonemizer::{backend_for, Backend};
use dengjen_tts_core::{DengjenError, DengjenResult};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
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
}

pub(crate) fn load_model_config(
    config_path: &Path,
) -> DengjenResult<(ModelConfig, PiperSynthesisConfig)> {
    let file = File::open(config_path).map_err(|why| {
        DengjenError::FailedToLoadResource(format!(
            "Failed to load model config: `{}`. Caused by: `{}`",
            config_path.display(),
            why
        ))
    })?;
    let model_config: ModelConfig = serde_json::from_reader(file).map_err(|why| {
        DengjenError::FailedToLoadResource(format!(
            "Failed to parse model config from file: `{}`. Caused by: `{}`",
            config_path.display(),
            why
        ))
    })?;
    let synth_config = PiperSynthesisConfig {
        speaker: None,
        noise_scale: model_config.inference.noise_scale,
        length_scale: model_config.inference.length_scale,
        noise_w: model_config.inference.noise_w,
    };
    Ok((model_config, synth_config))
}

/// Encodes a sentence as BOS, PAD, each matched phoneme id followed by PAD, then EOS.
pub fn map_phonemes_to_ids(
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    phonemes: &str,
    pad_id: i64,
    bos_id: i64,
    eos_id: i64,
) -> Vec<i64> {
    encode_between(
        &[bos_id, pad_id],
        phoneme_id_map,
        phonemes,
        pad_id,
        eos_id,
        |_| true,
    )
}

/// Whether upstream Piper pads after a pinyin symbol: tones and pauses only, never initials or
/// finals.
pub(crate) fn ends_pinyin_group(symbol: &str) -> bool {
    matches!(
        symbol,
        "1" | "2"
            | "3"
            | "4"
            | "5"
            | "。"
            | "."
            | "？"
            | "?"
            | "！"
            | "!"
            | "—"
            | "…"
            | "、"
            | "，"
            | ","
            | "："
            | ":"
            | "；"
            | ";"
            | " "
    )
}

/// Encodes `phonemes` after `prefix`, then `eos_id`. A matched id is followed by `pad_id` when
/// `pads_after` accepts the matched symbol.
pub(crate) fn encode_between(
    prefix: &[i64],
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    phonemes: &str,
    pad_id: i64,
    eos_id: i64,
    pads_after: fn(&str) -> bool,
) -> Vec<i64> {
    let mut longest_entry_by_first_char: HashMap<char, usize> = HashMap::new();
    for entry in phoneme_id_map.keys() {
        let mut entry_chars = entry.chars();
        if let Some(first) = entry_chars.next() {
            let len = 1 + entry_chars.count();
            let slot = longest_entry_by_first_char.entry(first).or_insert(0);
            *slot = (*slot).max(len);
        }
    }
    let chars: Vec<char> = phonemes.chars().collect();

    let mut phoneme_ids = Vec::with_capacity(prefix.len() + chars.len() * 2 + 1);
    phoneme_ids.extend_from_slice(prefix);
    let mut cursor = 0;
    while let Some(current) = chars.get(cursor) {
        let longest_entry = longest_entry_by_first_char
            .get(current)
            .copied()
            .unwrap_or(0);
        let widest = longest_entry.min(chars.len() - cursor);

        let matched = (1..=widest).rev().find_map(|width| {
            let candidate: String = chars.iter().skip(cursor).take(width).collect();
            phoneme_id_map
                .get(&candidate)
                .and_then(|entry| entry.first().map(|&id| (width, id, pads_after(&candidate))))
        });
        match matched {
            Some((width, id, padded)) => {
                phoneme_ids.push(id);
                if padded {
                    phoneme_ids.push(pad_id);
                }
                cursor += width;
            }
            None => cursor += 1,
        }
    }
    phoneme_ids.push(eos_id);
    phoneme_ids
}

pub(crate) fn resolve_default_speaker_id(config: &ModelConfig) -> i64 {
    config.default_speaker_id.unwrap_or(0)
}

fn matched_language_id(config: &ModelConfig) -> Option<i64> {
    let piper_plus = config.piper_plus.as_ref();
    let code = config.language.as_ref().map(|lang| lang.code.as_str());
    let prefix = code
        .and_then(|c| c.split_once(['_', '-']))
        .map(|(prefix, _)| prefix);
    piper_plus.and_then(|p| p.language_id).or_else(|| {
        [
            piper_plus.and_then(|p| p.language_family.as_deref()),
            code,
            prefix,
        ]
        .into_iter()
        .flatten()
        .find_map(|key| config.language_id_map.get(key).copied())
    })
}

pub(crate) fn resolve_default_language_id(config: &ModelConfig) -> i64 {
    matched_language_id(config).unwrap_or(0)
}

/// Rejects a voice whose `language_id_map` offers several languages but selects none of them.
pub(crate) fn require_language_id(config: &ModelConfig) -> DengjenResult<()> {
    if config.language_id_map.len() > 1 && matched_language_id(config).is_none() {
        return Err(DengjenError::InvalidConfiguration(
            "Voice config selects no entry of its `language_id_map`; set `piper_plus.language_id`"
                .to_string(),
        ));
    }
    Ok(())
}

/// Resolves a PUA-mapped OpenJTalk character against `phoneme_id_map`, applying legacy v1.0
/// (`css10_ja` 53-symbol) fallbacks for `N` variants, extended question markers, and devoiced
/// vowels when the exact symbol is absent.
///
/// Shared by phonemization (`resolve_char_for_vocab`) and ID encoding (`encode_openjtalk`) so
/// kept tokens and prosody rows cannot drift out of alignment.
pub(crate) fn resolve_openjtalk_symbol(
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    ch: char,
) -> Option<(char, i64)> {
    let exact = |target: char| -> Option<(char, i64)> {
        let mut buf = [0_u8; 4];
        let id = phoneme_id_map
            .get(target.encode_utf8(&mut buf))
            .and_then(|ids| ids.first().copied())?;
        Some((target, id))
    };
    if let Some(hit) = exact(ch) {
        return Some(hit);
    }
    match ch {
        '\u{E019}' | '\u{E01A}' | '\u{E01B}' | '\u{E01C}' => exact('N'),
        '\u{E016}' | '\u{E017}' | '\u{E018}' => exact('?').or_else(|| exact('$')),
        '?' => exact('$'),
        'A' => exact('a'),
        'I' => exact('i'),
        'U' => exact('u'),
        'E' => exact('e'),
        'O' => exact('o'),
        _ => None,
    }
}

fn lookup_openjtalk_char(phoneme_id_map: &HashMap<String, Vec<i64>>, ch: char) -> Option<i64> {
    resolve_openjtalk_symbol(phoneme_id_map, ch).map(|(_, id)| id)
}

/// Encodes an OpenJTalk token sequence without inter-phoneme `PAD` insertion.
///
/// OpenJTalk emits `^`, inline Kurihara accent markers (`[`, `]`, `#`), `pau` pauses (`_`), and
/// sentence-final markers (`$`, `?`, `?!`, `?.`, `?~`) directly in the phoneme sequence.
pub(crate) fn encode_openjtalk(
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    phonemes: &str,
    bos_id: i64,
    eos_id: i64,
) -> Vec<i64> {
    let phonemes = crate::phonemize::strip_inline_prosody(phonemes);
    let chars: Vec<char> = phonemes.chars().collect();
    let starts_with_bos = chars.first() == Some(&'^');
    let ends_with_eos = chars.len() > usize::from(starts_with_bos)
        && chars
            .last()
            .is_some_and(|&c| matches!(c, '$' | '?' | '\u{E016}' | '\u{E017}' | '\u{E018}'));

    let mut ids = Vec::with_capacity(chars.len() + 2);
    if !starts_with_bos {
        ids.push(bos_id);
    }
    for (idx, &ch) in chars.iter().enumerate() {
        if idx == 0 && starts_with_bos {
            ids.push(lookup_openjtalk_char(phoneme_id_map, '^').unwrap_or(bos_id));
        } else if idx + 1 == chars.len() && ends_with_eos {
            ids.push(lookup_openjtalk_char(phoneme_id_map, ch).unwrap_or(eos_id));
        } else if let Some(id) = lookup_openjtalk_char(phoneme_id_map, ch) {
            ids.push(id);
        } else {
            tracing::warn!(phoneme = %ch.escape_unicode(), "dropping a phoneme the voice cannot encode");
        }
    }
    if !ends_with_eos {
        ids.push(eos_id);
    }
    ids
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

    fn single_char_phoneme_map() -> HashMap<String, Vec<i64>> {
        HashMap::from([
            ("^".to_string(), vec![1]),
            ("$".to_string(), vec![2]),
            ("_".to_string(), vec![3]),
            ("a".to_string(), vec![4]),
            ("b".to_string(), vec![5]),
        ])
    }

    #[test]
    fn map_phonemes_to_ids_wraps_with_bos_pad_and_eos() {
        let map = single_char_phoneme_map();
        let ids = map_phonemes_to_ids(&map, "ab", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 4, 3, 5, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_skips_unknown_chars() {
        let map = single_char_phoneme_map();
        let ids = map_phonemes_to_ids(&map, "azb", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 4, 3, 5, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_skips_an_entry_with_an_empty_id_list_instead_of_panicking() {
        let mut map = single_char_phoneme_map();
        map.insert("z".to_string(), vec![]);
        let ids = map_phonemes_to_ids(&map, "azb", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 4, 3, 5, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_greedily_matches_multi_char_cluster_over_single_chars() {
        let mut map = single_char_phoneme_map();
        map.insert("aɪ".to_string(), vec![161]);
        map.insert("ɪ".to_string(), vec![99]);
        let ids = map_phonemes_to_ids(&map, "aɪ", 3, 1, 2);
        assert_eq!(ids, vec![1, 3, 161, 3, 2]);
    }

    #[test]
    fn map_phonemes_to_ids_matches_correctly_when_key_lengths_vary_by_starting_character() {
        let map = HashMap::from([
            ("aaaaaaaaaa".to_string(), vec![1]),
            ("b".to_string(), vec![2]),
            ("ba".to_string(), vec![3]),
        ]);
        let ids = map_phonemes_to_ids(&map, "ba", 0, 100, 200);

        assert_eq!(ids, vec![100, 0, 3, 0, 200]);
    }

    #[test]
    fn resolve_default_speaker_id_uses_configured_value() {
        let config = ModelConfig {
            default_speaker_id: Some(7),
            ..Default::default()
        };
        assert_eq!(resolve_default_speaker_id(&config), 7);
    }

    #[test]
    fn resolve_default_speaker_id_falls_back_to_zero_when_unset() {
        let config = ModelConfig {
            default_speaker_id: None,
            ..Default::default()
        };
        assert_eq!(resolve_default_speaker_id(&config), 0);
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
        assert_eq!(resolve_default_language_id(&stamped), 4);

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
        assert_eq!(resolve_default_language_id(&from_map), 3);
        assert_eq!(resolve_default_language_id(&ModelConfig::default()), 0);
    }

    #[test]
    fn encode_openjtalk_preserves_inline_markers_and_applies_v1_vocab_fallbacks() {
        let v10_map = HashMap::from([
            ("_".to_string(), vec![0]),
            ("^".to_string(), vec![1]),
            ("$".to_string(), vec![2]),
            ("?".to_string(), vec![3]),
            ("[".to_string(), vec![5]),
            ("k".to_string(), vec![20]),
            ("o".to_string(), vec![11]),
            ("N".to_string(), vec![17]),
            ("u".to_string(), vec![9]),
        ]);
        // ^ k [ o N_ng U ?!  ->  [1, 20, 5, 11, 17, 9, 3] with no inter-phoneme PAD (0)
        let ids = encode_openjtalk(&v10_map, "^k[o\u{E01B}U\u{E016}", 1, 2);
        assert_eq!(ids, vec![1, 20, 5, 11, 17, 9, 3]);

        // Bare phoneme string without ^ / $ gets wrapped in bos_id and eos_id
        assert_eq!(encode_openjtalk(&v10_map, "ko", 1, 2), vec![1, 20, 11, 2]);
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
        assert!(require_language_id(&with_map(&[])).is_ok());
        assert!(require_language_id(&with_map(&[("ja", 0)])).is_ok());
        assert!(matches!(
            require_language_id(&with_map(&[("ja", 0), ("en", 1)])),
            Err(DengjenError::InvalidConfiguration(message)) if message.contains("language_id_map")
        ));
    }

    #[test]
    fn load_model_config_errors_when_file_does_not_exist() {
        let path = std::path::Path::new("/nonexistent-piper-config-xyz.json");
        let result = load_model_config(path);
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
        let result = load_model_config(&path);
        std::fs::remove_file(&path).ok();
        assert!(matches!(result, Err(DengjenError::FailedToLoadResource(_))));
    }
}
