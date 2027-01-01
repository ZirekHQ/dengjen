//! The phonemizer that a voice names.

mod espeak;
mod pinyin;

use crate::config::{PhonemizerConfig, MODEL_DIR_FIELD};
use crate::phone_sequence::PhoneTone;
use dengjen_tts_core::{subfolder_within, ConfinedFolder, DengjenResult};
use pinyin::PinyinPhonemizer;
use std::path::Path;

fn model_folder(folder: &ConfinedFolder, model_dir: &Path) -> DengjenResult<ConfinedFolder> {
    let relative = model_dir.strip_prefix(folder.path()).unwrap_or(model_dir);
    if relative.as_os_str().is_empty() {
        return Ok(folder.clone());
    }
    subfolder_within(folder, MODEL_DIR_FIELD, &relative.to_string_lossy())
}

pub(crate) enum Phonemizer {
    Espeak { voice: String },
    Pinyin(Box<PinyinPhonemizer>),
}

impl Phonemizer {
    /// Loads the files of `config`, which must be inside `folder`.
    pub(crate) fn load(config: PhonemizerConfig, folder: &ConfinedFolder) -> DengjenResult<Self> {
        match config {
            PhonemizerConfig::Espeak { voice } => Ok(Self::Espeak { voice }),
            PhonemizerConfig::Pinyin { model_dir } => {
                let phonemizer = PinyinPhonemizer::load(&model_folder(folder, &model_dir)?)?;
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
