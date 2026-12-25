//! eSpeak phones: one entry per sentence, without a tone.

use crate::phone_sequence::PhoneTone;
use dengjen_tts_core::DengjenResult;

#[cfg(feature = "espeak")]
pub(super) fn sentences(text: &str, voice: &str) -> DengjenResult<Vec<Vec<PhoneTone>>> {
    use crate::phone_sequence::NO_TONE;
    use dengjen_phonemizer::{phonemize, Backend};

    Ok(phonemize(Backend::Espeak, text, voice)?
        .to_vec()
        .into_iter()
        .map(|sentence| vec![(sentence, NO_TONE.to_string())])
        .collect())
}

#[cfg(not(feature = "espeak"))]
pub(super) fn sentences(_text: &str, _voice: &str) -> DengjenResult<Vec<Vec<PhoneTone>>> {
    Err(dengjen_tts_core::DengjenError::PhonemizationError(
        "MeloTTS espeak phonemization requires the `espeak` feature (GPL-3.0-or-later, via espeak-ng), but it is disabled".to_string(),
    ))
}
