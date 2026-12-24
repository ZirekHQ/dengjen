//! Text to Kokoro phonemes with eSpeak NG.

use dengjen_tts_core::{DengjenError, DengjenResult};

#[cfg(any(test, feature = "espeak"))]
mod espeak;

/// The eSpeak language of a voice, which the first letter of its name selects.
///
/// # Errors
///
/// [`DengjenError::PhonemizationError`] if the name is shorter than two characters or no language
/// has its first letter. Uppercase letters have none.
pub(crate) fn espeak_language_for_voice(voice: &str) -> DengjenResult<&'static str> {
    preset_language(voice).ok_or_else(|| {
        DengjenError::PhonemizationError(format!(
            "Kokoro preset `{voice}` has no known language prefix"
        ))
    })
}

fn preset_language(voice: &str) -> Option<&'static str> {
    let mut letters = voice.chars();
    let (prefix, _) = (letters.next()?, letters.next()?);
    match prefix {
        'a' => Some("en-US"),
        'b' => Some("en-GB-x-rp"),
        'j' => Some("ja"),
        'z' => Some("cmn"),
        'e' => Some("es"),
        'f' => Some("fr"),
        'h' => Some("hi"),
        'i' => Some("it"),
        'p' => Some("pt-BR"),
        _ => None,
    }
}

/// The Kokoro phonemes of `text`, one string per sentence. `language` is an eSpeak language.
///
/// # Errors
///
/// [`DengjenError::PhonemizationError`] if eSpeak NG fails or does not know the language.
#[cfg(feature = "espeak")]
pub fn text_to_kokoro_phonemes(text: &str, language: &str) -> DengjenResult<Vec<String>> {
    use dengjen_phonemizer::Backend;

    let phonemes = dengjen_phonemizer::phonemize(Backend::Espeak, text, language)?;
    let sentences = phonemes.sentences().iter();
    Ok(sentences
        .map(|ipa| espeak::espeak_ipa_to_kokoro(ipa))
        .collect())
}

/// Always fails: this build lacks the `espeak` feature.
///
/// # Errors
///
/// [`DengjenError::PhonemizationError`].
#[cfg(not(feature = "espeak"))]
pub fn text_to_kokoro_phonemes(_text: &str, _language: &str) -> DengjenResult<Vec<String>> {
    Err(DengjenError::PhonemizationError(
        "Kokoro phonemization requires the `espeak` feature (GPL-3.0-or-later, via espeak-ng), but it is disabled".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_letter_of_a_voice_selects_its_language() {
        let cases = [
            ("af_heart", "en-US"),
            ("bf_emma", "en-GB-x-rp"),
            ("jf_alpha", "ja"),
            ("zf_xiaobei", "cmn"),
            ("ef_dora", "es"),
            ("ff_siwis", "fr"),
            ("hf_alpha", "hi"),
            ("if_sara", "it"),
            ("pf_dora", "pt-BR"),
            ("af", "en-US"),
        ];
        for (voice, language) in cases {
            assert_eq!(espeak_language_for_voice(voice).unwrap(), language);
        }
    }

    #[test]
    fn a_voice_without_a_known_prefix_is_a_phonemization_error() {
        for voice in ["test_voice", "xf_nobody", "", "a"] {
            let error = espeak_language_for_voice(voice).unwrap_err();
            let message = format!("Kokoro preset `{voice}` has no known language prefix");
            assert!(
                matches!(&error, DengjenError::PhonemizationError(text) if *text == message),
                "{error:?}"
            );
        }
    }
}
