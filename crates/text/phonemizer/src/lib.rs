#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]
//! Routes each language to the engine that turns its text into IPA phonemes.
//!
//! Every IPA phonemization in the model backends goes through [`text_to_phonemes`] or
//! [`phonemize`], so [`EDENG_LANGUAGES`] alone decides which languages eSpeak NG still reads.

use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};

#[cfg(feature = "espeak")]
pub use dengjen_espeak_phonemizer as espeak;

/// Languages that eDeng phonemizes instead of eSpeak NG, named by eSpeak NG voice code. Moving
/// a language here changes the phonemes of every voice in it, so a voice trained on eSpeak NG's
/// phonemes for that language must be retrained first.
pub const EDENG_LANGUAGES: &[&str] = &[
    #[cfg(feature = "kurmanji")]
    "ku",
];

/// A text-to-phoneme engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Backend {
    /// eSpeak NG, through `dengjen-espeak-phonemizer` (the `espeak` feature).
    Espeak,
    /// eDeng (the `kurmanji` feature for Kurmanji).
    Edeng,
}

/// The backend [`EDENG_LANGUAGES`] picks for `language`.
pub fn backend_for(language: &str) -> Backend {
    if EDENG_LANGUAGES.contains(&language) {
        Backend::Edeng
    } else {
        Backend::Espeak
    }
}

/// Phonemizes `text` in `language` through the backend [`backend_for`] picks: one IPA string per
/// sentence, with stress marks and clause punctuation.
pub fn text_to_phonemes(text: &str, language: &str) -> DengjenResult<Phonemes> {
    phonemize(backend_for(language), text, language)
}

/// Phonemizes `text` in `language` through `backend`, for callers that pin a backend.
///
/// Returns `PhonemizationError` when `backend` is compiled out, does not read `language`, or
/// fails.
pub fn phonemize(backend: Backend, text: &str, language: &str) -> DengjenResult<Phonemes> {
    match backend {
        Backend::Espeak => espeak_phonemes(text, language),
        Backend::Edeng => edeng_phonemes(text, language),
    }
}

#[cfg(feature = "espeak")]
fn espeak_phonemes(text: &str, language: &str) -> DengjenResult<Phonemes> {
    dengjen_espeak_phonemizer::text_to_phonemes(text, language, None, true, false)
        .map(Phonemes::from)
        .map_err(|e| {
            DengjenError::PhonemizationError(format!(
                "Failed to phonemize given text using espeak-ng. Error: {e}"
            ))
        })
}

#[cfg(not(feature = "espeak"))]
fn espeak_phonemes(_text: &str, language: &str) -> DengjenResult<Phonemes> {
    Err(DengjenError::PhonemizationError(format!(
        "Phonemizing `{language}` needs eSpeak NG, but the `espeak` feature (GPL-3.0-or-later, via espeak-ng) is disabled"
    )))
}

#[cfg(feature = "kurmanji")]
fn edeng_phonemes(text: &str, language: &str) -> DengjenResult<Phonemes> {
    let engine = match language {
        "ku" | "kmr" => kurmanji()?,
        _ => return Err(no_edeng_pack(language)),
    };
    let read = engine.phonemize(&edeng::Input::text(text));
    Ok(read
        .sentences
        .iter()
        .map(edeng::Sentence::text)
        .collect::<Vec<_>>()
        .into())
}

#[cfg(not(feature = "kurmanji"))]
fn edeng_phonemes(_text: &str, language: &str) -> DengjenResult<Phonemes> {
    Err(no_edeng_pack(language))
}

fn no_edeng_pack(language: &str) -> DengjenError {
    DengjenError::PhonemizationError(format!(
        "eDeng has no language pack for `{language}` in this build (Kurmanji needs the `kurmanji` feature)"
    ))
}

#[cfg(feature = "kurmanji")]
fn kurmanji() -> DengjenResult<&'static edeng::Phonemizer> {
    static ENGINE: std::sync::OnceLock<Result<edeng::Phonemizer, String>> =
        std::sync::OnceLock::new();
    ENGINE
        .get_or_init(|| edeng_kmr::phonemizer().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| {
            DengjenError::PhonemizationError(format!("eDeng's Kurmanji pack failed to load: {e}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phonemization_error(result: DengjenResult<Phonemes>) -> String {
        match result {
            Err(DengjenError::PhonemizationError(msg)) => msg,
            Err(other) => panic!("expected a PhonemizationError, got {other:?}"),
            Ok(phonemes) => panic!("expected a PhonemizationError, got {:?}", phonemes.to_vec()),
        }
    }

    #[test]
    fn languages_outside_the_table_stay_on_espeak() {
        for language in ["en-us", "ar", "cmn", "kmr-x"] {
            assert_eq!(backend_for(language), Backend::Espeak, "{language}");
        }
    }

    #[cfg(feature = "kurmanji")]
    #[test]
    fn kurmanji_routes_to_edeng() {
        assert_eq!(backend_for("ku"), Backend::Edeng);
    }

    #[cfg(not(feature = "kurmanji"))]
    #[test]
    fn kurmanji_stays_on_espeak_without_the_kurmanji_feature() {
        assert_eq!(backend_for("ku"), Backend::Espeak);
    }

    #[cfg(feature = "kurmanji")]
    #[test]
    fn kurmanji_text_reads_through_edeng() {
        let phonemes = text_to_phonemes("Silav. Tu çawa yî?", "ku").unwrap();
        assert_eq!(
            phonemes.to_vec(),
            vec!["sɪlˈav.".to_string(), "tʊ tʃˈawa jˈi?".to_string()]
        );
    }

    #[cfg(feature = "kurmanji")]
    #[test]
    fn the_kmr_code_reads_the_same_pack() {
        assert_eq!(
            phonemize(Backend::Edeng, "Silav", "kmr").unwrap().to_vec(),
            phonemize(Backend::Edeng, "Silav", "ku").unwrap().to_vec()
        );
    }

    #[test]
    fn edeng_reports_a_language_it_has_no_pack_for() {
        let msg = phonemization_error(phonemize(Backend::Edeng, "hello", "en-us"));
        assert!(msg.contains("`en-us`"), "{msg}");
    }

    #[cfg(not(feature = "kurmanji"))]
    #[test]
    fn edeng_names_the_missing_kurmanji_feature() {
        let msg = phonemization_error(phonemize(Backend::Edeng, "Silav", "ku"));
        assert!(msg.contains("`kurmanji` feature"), "{msg}");
    }

    #[cfg(not(feature = "espeak"))]
    #[test]
    fn espeak_names_the_missing_espeak_feature() {
        let msg = phonemization_error(text_to_phonemes("hello", "en-us"));
        assert!(msg.contains("`espeak` feature"), "{msg}");
    }

    #[cfg(feature = "espeak")]
    #[test]
    fn espeak_errors_keep_the_inner_espeak_message() {
        let msg = phonemization_error(phonemize(Backend::Espeak, "hello", "not-a-real-language"));
        assert!(
            msg.starts_with("Failed to phonemize given text using espeak-ng."),
            "{msg}"
        );
    }
}
