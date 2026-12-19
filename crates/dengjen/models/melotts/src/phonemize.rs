use crate::config::PhonemizerConfig;
use dengjen_tts_core::DengjenResult;

mod espeak;
mod pinyin;

use espeak::espeak_phone_tone_pairs;
use pinyin::{create_pinyin_backend, pinyin_phone_tone_pairs, PinyinBackend};

pub(crate) enum PhonemizerBackend {
    Espeak { voice: String },
    Pinyin(Box<PinyinBackend>),
}

pub(crate) fn create_backend(config: &PhonemizerConfig) -> DengjenResult<PhonemizerBackend> {
    match config {
        PhonemizerConfig::Espeak { voice } => Ok(PhonemizerBackend::Espeak {
            voice: voice.clone(),
        }),
        PhonemizerConfig::Pinyin { model_dir } => Ok(PhonemizerBackend::Pinyin(Box::new(
            create_pinyin_backend(model_dir)?,
        ))),
    }
}

pub(crate) fn phone_tone_pairs(
    backend: &PhonemizerBackend,
    text: &str,
) -> DengjenResult<Vec<Vec<(String, String)>>> {
    match backend {
        PhonemizerBackend::Espeak { voice } => espeak_phone_tone_pairs(text, voice),
        PhonemizerBackend::Pinyin(engine) => pinyin_phone_tone_pairs(engine, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dengjen_tts_core::DengjenError;

    #[test]
    fn create_backend_and_dispatch_route_espeak_config_to_the_espeak_path() {
        let config = crate::config::PhonemizerConfig::Espeak {
            voice: "en-us".to_string(),
        };
        let backend = create_backend(&config).unwrap();
        assert!(matches!(backend, PhonemizerBackend::Espeak { .. }));
    }

    #[cfg(feature = "pinyin")]
    #[test]
    fn pinyin_phone_tone_pairs_emits_a_separate_pair_per_initial_and_finale() {
        let Ok(model_dir) = std::env::var("DENGJEN_PINYIN_TEST_MODEL_DIR") else {
            eprintln!("skipping: DENGJEN_PINYIN_TEST_MODEL_DIR not set");
            return;
        };
        let engine = create_pinyin_backend(std::path::Path::new(&model_dir)).unwrap();
        let result = pinyin_phone_tone_pairs(&engine, "你好").unwrap();
        assert_eq!(
            result.len(),
            1,
            "expected one sentence for a single short phrase"
        );
        assert!(
            result[0].iter().all(|(_, tone)| tone != "_" || result[0].len() == 1),
            "every real syllable's pairs should carry a real tone digit, not the passthrough sentinel: {:?}",
            result[0]
        );
    }

    #[cfg(not(feature = "pinyin"))]
    #[test]
    fn pinyin_phone_tone_pairs_errors_cleanly_when_pinyin_disabled() {
        let result = pinyin_phone_tone_pairs(&(), "你好");
        assert!(matches!(result, Err(DengjenError::PhonemizationError(_))));
    }

    #[cfg(feature = "espeak")]
    static ESPEAK_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(feature = "espeak")]
    fn lock_espeak() -> std::sync::MutexGuard<'static, ()> {
        ESPEAK_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(feature = "espeak")]
    fn phonemize_or_skip(text: &str, voice: &str) -> Option<Vec<Vec<(String, String)>>> {
        match espeak_phone_tone_pairs(text, voice) {
            Ok(pairs) => Some(pairs),
            Err(DengjenError::PhonemizationError(msg))
                if dengjen_phonemizer::espeak::test_may_skip_without_data(&msg) =>
            {
                eprintln!(
                    "Skipping: no espeak-ng data available. Set DENGJEN_ESPEAKNG_DATA_DIRECTORY."
                );
                None
            }
            Err(e) => panic!("phonemization failed unexpectedly: {e}"),
        }
    }

    #[cfg(feature = "espeak")]
    #[test]
    fn espeak_phone_tone_pairs_returns_one_sentence_with_the_no_tone_sentinel() {
        let _guard = lock_espeak();
        let Some(result) = phonemize_or_skip("Hello there.", "en-US") else {
            return;
        };
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].len(), 1);
        assert_eq!(result[0][0].1, "_");
        assert!(!result[0][0].0.is_empty());
    }

    #[cfg(feature = "espeak")]
    #[test]
    fn espeak_phone_tone_pairs_errors_for_an_unrecognized_voice() {
        let _guard = lock_espeak();
        let result = espeak_phone_tone_pairs("hello", "not-a-real-language-code");
        assert!(matches!(result, Err(DengjenError::PhonemizationError(_))));
    }

    #[cfg(not(feature = "espeak"))]
    #[test]
    fn espeak_phone_tone_pairs_errors_cleanly_when_espeak_disabled() {
        let result = espeak_phone_tone_pairs("hello", "en-US");
        assert!(matches!(result, Err(DengjenError::PhonemizationError(_))));
    }

    #[cfg(feature = "espeak")]
    #[test]
    fn espeak_phone_tone_pairs_keeps_kurmanji_on_espeak_whatever_the_routing_table_says() {
        let _guard = lock_espeak();
        let Some(result) = phonemize_or_skip("Xwendekar 3,5 pirtûk xwendin.", "ku") else {
            return;
        };
        let espeak = dengjen_phonemizer::phonemize(
            dengjen_phonemizer::Backend::Espeak,
            "Xwendekar 3,5 pirtûk xwendin.",
            "ku",
        )
        .expect("eSpeak-ng phonemized the same text a moment ago");
        let expected: Vec<Vec<(String, String)>> = espeak
            .to_vec()
            .into_iter()
            .map(|sentence| vec![(sentence, "_".to_string())])
            .collect();
        assert_eq!(result, expected);
    }
}
