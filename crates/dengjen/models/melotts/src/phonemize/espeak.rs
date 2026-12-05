#[cfg(not(feature = "espeak"))]
pub(super) use disabled::espeak_phone_tone_pairs;
#[cfg(feature = "espeak")]
pub(super) use enabled::espeak_phone_tone_pairs;

#[cfg(feature = "espeak")]
mod enabled {
    use dengjen_tts_core::{DengjenError, DengjenResult};

    pub(crate) fn espeak_phone_tone_pairs(
        text: &str,
        voice: &str,
    ) -> DengjenResult<Vec<Vec<(String, String)>>> {
        let sentences = dengjen_espeak_phonemizer::text_to_phonemes(text, voice, None, true, false)
            .map_err(|e| DengjenError::PhonemizationError(e.to_string()))?;
        Ok(sentences
            .into_iter()
            .map(|sentence| vec![(sentence, "_".to_string())])
            .collect())
    }
}

#[cfg(not(feature = "espeak"))]
mod disabled {
    use dengjen_tts_core::{DengjenError, DengjenResult};

    pub(crate) fn espeak_phone_tone_pairs(
        _text: &str,
        _voice: &str,
    ) -> DengjenResult<Vec<Vec<(String, String)>>> {
        Err(DengjenError::PhonemizationError(
            "MeloTTS espeak phonemization requires the `espeak` feature (GPL-3.0-or-later, via espeak-ng), but it is disabled".to_string(),
        ))
    }
}
