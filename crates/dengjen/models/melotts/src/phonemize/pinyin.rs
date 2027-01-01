//! Pinyin phones: the initial and the finale of a syllable, both with its tone.

#[cfg(not(feature = "pinyin"))]
pub(super) use disabled::PinyinPhonemizer;
#[cfg(feature = "pinyin")]
pub(super) use enabled::PinyinPhonemizer;

#[cfg(feature = "pinyin")]
mod enabled {
    use crate::phone_sequence::{PhoneTone, NO_TONE};
    use dengjen_pinyin_phonemizer::{
        create_pinyin_engine_in, text_to_pinyin_tokens, PinyinEngine, PinyinToken,
    };
    use dengjen_tts_core::{ConfinedFolder, DengjenResult};

    pub(crate) struct PinyinPhonemizer(PinyinEngine);

    impl PinyinPhonemizer {
        pub(crate) fn load(folder: &ConfinedFolder) -> DengjenResult<Self> {
            create_pinyin_engine_in(folder).map(Self)
        }

        pub(crate) fn sentences(&self, text: &str) -> DengjenResult<Vec<Vec<PhoneTone>>> {
            Ok(text_to_pinyin_tokens(&self.0, text)?
                .into_iter()
                .map(|tokens| tokens.into_iter().flat_map(phones).collect())
                .collect())
        }
    }

    fn phones(token: PinyinToken) -> Vec<PhoneTone> {
        match token {
            PinyinToken::Syllable {
                initial,
                finale,
                tone,
            } => {
                let initial = Some(initial).filter(|initial| !initial.is_empty());
                initial
                    .into_iter()
                    .chain([finale])
                    .map(|part| (part, tone.to_string()))
                    .collect()
            }
            PinyinToken::Passthrough(text) => vec![(text, NO_TONE.to_string())],
            _ => Vec::new(),
        }
    }
}

#[cfg(not(feature = "pinyin"))]
mod disabled {
    use crate::phone_sequence::PhoneTone;
    use dengjen_tts_core::{ConfinedFolder, DengjenError, DengjenResult};
    use std::convert::Infallible;

    /// Cannot be created without the `pinyin` feature.
    pub(crate) struct PinyinPhonemizer(Infallible);

    impl PinyinPhonemizer {
        pub(crate) fn load(_folder: &ConfinedFolder) -> DengjenResult<Self> {
            Err(DengjenError::PhonemizationError(
                "MeloTTS pinyin phonemization requires the `pinyin` feature, but it is disabled"
                    .to_string(),
            ))
        }

        pub(crate) fn sentences(&self, _text: &str) -> DengjenResult<Vec<Vec<PhoneTone>>> {
            match self.0 {}
        }
    }
}
