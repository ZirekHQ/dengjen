//! The phonemizer that a voice names.

mod espeak;
mod pinyin;

use crate::config::PhonemizerConfig;
use crate::phone_sequence::PhoneTone;
use dengjen_tts_core::DengjenResult;
use pinyin::PinyinPhonemizer;

pub(crate) enum Phonemizer {
    Espeak { voice: String },
    Pinyin(Box<PinyinPhonemizer>),
}

impl Phonemizer {
    pub(crate) fn load(config: PhonemizerConfig) -> DengjenResult<Self> {
        match config {
            PhonemizerConfig::Espeak { voice } => Ok(Self::Espeak { voice }),
            PhonemizerConfig::Pinyin { model_dir } => {
                let phonemizer = PinyinPhonemizer::load(&model_dir)?;
                Ok(Self::Pinyin(Box::new(phonemizer)))
            }
        }
    }

    /// The phones of each sentence in `text`.
    pub(crate) fn sentences(&self, text: &str) -> DengjenResult<Vec<Vec<PhoneTone>>> {
        match self {
            Self::Espeak { voice } => espeak::sentences(text, voice),
            Self::Pinyin(phonemizer) => phonemizer.sentences(text),
        }
    }
}
