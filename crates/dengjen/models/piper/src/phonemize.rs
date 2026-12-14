use crate::config::{ModelConfig, PhonemeType};
#[cfg(any(test, not(feature = "kurmanji")))]
use dengjen_tts_core::DengjenError;
use dengjen_tts_core::{DengjenResult, Phonemes};
use std::collections::HashMap;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

mod hebrew;
mod multilingual;
mod openjtalk;
mod pinyin;
mod pua;
#[cfg(feature = "espeak")]
mod tashkeel;

use hebrew::Hebrew;
use multilingual::Multilingual;
use openjtalk::Openjtalk;
pub(crate) use openjtalk::{split_inline_prosody, strip_inline_prosody};
use pinyin::Pinyin;
pub(crate) use pua::{pua_to_raw_ipa_alias, token_to_pua};
#[cfg(feature = "espeak")]
use tashkeel::Tashkeel;

#[cfg(all(feature = "tashkeel", feature = "espeak"))]
fn should_diacritize(voice: &str) -> bool {
    voice == "ar"
}

/// The optional engines a voice needs besides its ONNX model. A disabled Hebrew or pinyin
/// engine returns an error on use; a disabled diacritizer returns the text unchanged.
#[derive(Default)]
pub(crate) struct PhonemeEngines {
    #[cfg(feature = "espeak")]
    tashkeel: Tashkeel,
    hebrew: Hebrew,
    pinyin: Pinyin,
    openjtalk: Openjtalk,
    multilingual: Multilingual,
}

impl PhonemeEngines {
    pub(crate) fn load(
        config: &ModelConfig,
        config_path: &Path,
        records_prosody: bool,
    ) -> DengjenResult<Self> {
        Ok(Self {
            #[cfg(feature = "espeak")]
            tashkeel: Tashkeel::load(config)?,
            hebrew: Hebrew::load(config, config_path)?,
            pinyin: Pinyin::load(config, config_path)?,
            openjtalk: Openjtalk::load(config, config_path, records_prosody)?,
            multilingual: Multilingual::load(config, records_prosody)?,
        })
    }

    #[cfg(feature = "espeak")]
    pub(crate) fn diacritize<'a>(
        &self,
        voice: &str,
        text: &'a str,
    ) -> DengjenResult<std::borrow::Cow<'a, str>> {
        self.tashkeel.diacritize(voice, text)
    }
}

pub(crate) fn phonemize_dispatch(
    phoneme_type: PhonemeType,
    text: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
    engines: &PhonemeEngines,
) -> Option<DengjenResult<Phonemes>> {
    match phoneme_type {
        PhonemeType::Espeak => None,
        // Upstream Piper keys text voice maps by NFD codepoints.
        PhonemeType::Text => Some(Ok(vec![text.nfd().collect::<String>()].into())),
        PhonemeType::Hebrew => Some(engines.hebrew.phonemize(text)),
        PhonemeType::Pinyin => Some(engines.pinyin.phonemize(text)),
        PhonemeType::Openjtalk => Some(engines.openjtalk.phonemize(text, phoneme_id_map)),
        PhonemeType::Multilingual => Some(engines.multilingual.phonemize(
            text,
            phoneme_id_map,
            &engines.openjtalk,
            &engines.pinyin,
        )),
        #[cfg(feature = "kurmanji")]
        PhonemeType::Kurmanji => Some(dengjen_kurmanji_phonemizer::text_to_kurmanji_phonemes(text)),
        #[cfg(not(feature = "kurmanji"))]
        PhonemeType::Kurmanji => Some(Err(DengjenError::PhonemizationError(
            "Phonemization for phoneme_type `Kurmanji` requires the `kurmanji` feature".to_string(),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dispatch(phoneme_type: PhonemeType, text: &str) -> Option<DengjenResult<Phonemes>> {
        phonemize_dispatch(
            phoneme_type,
            text,
            &HashMap::new(),
            &PhonemeEngines::default(),
        )
    }

    #[test]
    fn phonemize_dispatch_falls_through_to_espeak_for_espeak_phoneme_type() {
        assert!(dispatch(PhonemeType::Espeak, "hello").is_none());
    }

    #[cfg(feature = "kurmanji")]
    #[test]
    fn phonemize_dispatch_runs_the_kurmanji_phonemizer_without_an_engine() {
        let result = dispatch(PhonemeType::Kurmanji, "Silav").unwrap().unwrap();
        assert_eq!(result.sentences(), &vec!["sɪlˈav.".to_string()]);
    }

    #[cfg(not(feature = "kurmanji"))]
    #[test]
    fn phonemize_dispatch_reports_the_missing_kurmanji_feature() {
        let result = dispatch(PhonemeType::Kurmanji, "Silav").unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn phonemize_dispatch_passes_text_through_unchanged_for_text_phoneme_type() {
        let result = dispatch(PhonemeType::Text, "hello").unwrap().unwrap();
        assert_eq!(result.sentences(), &vec!["hello".to_string()]);
    }

    #[test]
    fn text_voice_ids_for_a_precomposed_letter_match_the_decomposed_form() {
        let map = std::collections::HashMap::from([
            ("e".to_string(), vec![4]),
            ("\u{0301}".to_string(), vec![5]),
        ]);
        let ids = |text: &str| {
            let phonemes = dispatch(PhonemeType::Text, text).unwrap().unwrap();
            crate::config::map_phonemes_to_ids(&map, &phonemes.sentences()[0], 3, 1, 2)
        };
        assert_eq!(ids("\u{00E9}"), vec![1, 3, 4, 3, 5, 3, 2]);
        assert_eq!(ids("\u{00E9}"), ids("e\u{0301}"));
    }

    #[cfg(feature = "hebrew")]
    #[test]
    fn phonemize_dispatch_delegates_hebrew_to_the_hebrew_engine_when_present() {
        let result = dispatch(PhonemeType::Hebrew, "\u{05E9}\u{05DC}\u{05D5}\u{05DD}");
        assert!(result.unwrap().is_err());
    }

    #[cfg(not(feature = "hebrew"))]
    #[test]
    fn phonemize_dispatch_still_errors_on_hebrew_when_feature_disabled() {
        let result = dispatch(PhonemeType::Hebrew, "hello").unwrap();
        assert!(result.is_err());
    }

    #[cfg(feature = "pinyin")]
    #[test]
    fn phonemize_dispatch_delegates_pinyin_to_the_pinyin_engine_when_present() {
        let result = dispatch(PhonemeType::Pinyin, "\u{4F60}\u{597D}");
        assert!(result.unwrap().is_err());
    }

    #[cfg(not(feature = "pinyin"))]
    #[test]
    fn phonemize_dispatch_still_errors_on_pinyin_when_feature_disabled() {
        let result = dispatch(PhonemeType::Pinyin, "hello").unwrap();
        assert!(result.is_err());
    }

    #[cfg(feature = "japanese")]
    #[test]
    fn phonemize_dispatch_errors_on_openjtalk_when_dict_env_is_unset_in_default_engine() {
        let result = dispatch(PhonemeType::Openjtalk, "こんにちは").unwrap();
        assert!(
            matches!(result, Err(DengjenError::PhonemizationError(msg)) if msg.contains("DENGJEN_JA_DICT_DIR"))
        );
    }

    #[cfg(not(feature = "japanese"))]
    #[test]
    fn phonemize_dispatch_reports_missing_japanese_feature_on_openjtalk() {
        let result = dispatch(PhonemeType::Openjtalk, "こんにちは").unwrap();
        assert!(
            matches!(result, Err(DengjenError::PhonemizationError(msg)) if msg.contains("japanese"))
        );
    }

    #[cfg(all(feature = "tashkeel", not(feature = "espeak")))]
    #[test]
    fn an_arabic_voice_loads_no_diacritization_model_without_espeak() {
        let config = ModelConfig {
            espeak: crate::config::ESpeakConfig { voice: "ar".into() },
            ..Default::default()
        };
        let engines = PhonemeEngines::load(&config, Path::new("voice.onnx.json"), false).unwrap();
        // The pattern is exhaustive, so a diacritizer field breaks the build.
        let PhonemeEngines {
            hebrew: _,
            pinyin: _,
            openjtalk: _,
            multilingual: _,
        } = engines;
    }

    #[test]
    fn phonemize_dispatch_errors_on_unloaded_default_multilingual_engine() {
        let result = dispatch(PhonemeType::Multilingual, "Hello").unwrap();
        assert!(
            matches!(result, Err(DengjenError::PhonemizationError(msg)) if msg.contains("multilingual"))
        );
    }

    #[cfg(all(feature = "espeak", not(feature = "tashkeel")))]
    #[test]
    fn arabic_text_passes_through_unchanged_without_tashkeel() {
        let text = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";
        let engines = PhonemeEngines::default();
        assert_eq!(engines.diacritize("ar", text).unwrap(), text);
    }

    #[cfg(all(feature = "tashkeel", feature = "espeak"))]
    #[test]
    fn should_diacritize_true_for_arabic_voice_when_tashkeel_enabled() {
        assert!(should_diacritize("ar"));
    }

    #[cfg(all(feature = "tashkeel", feature = "espeak"))]
    #[test]
    fn should_diacritize_false_for_non_arabic_voice_when_tashkeel_enabled() {
        assert!(!should_diacritize("en-us"));
    }
}
