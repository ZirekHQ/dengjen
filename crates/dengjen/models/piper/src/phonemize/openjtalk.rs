//! Japanese text to phonemes with OpenJTalk.
//!
//! The engine needs the `japanese` feature. The prosody rows are read in every build, because a
//! caller may pass phonemes that another build produced.

mod prosody;

#[cfg(any(test, feature = "japanese"))]
mod characters;
#[cfg(any(test, feature = "japanese"))]
mod labels;
#[cfg(any(test, feature = "japanese"))]
mod numbers;
#[cfg(any(test, feature = "japanese"))]
mod sentences;
#[cfg(any(test, feature = "japanese"))]
mod tokens;

#[cfg(feature = "japanese")]
mod engine;
#[cfg(test)]
mod test_vocab;

#[cfg(not(feature = "japanese"))]
pub(super) use disabled::Openjtalk;
#[cfg(feature = "japanese")]
pub(super) use engine::Openjtalk;
pub(super) use prosody::format_sentence_output;
pub(crate) use prosody::{split_inline_prosody, strip_inline_prosody};

pub(crate) type SegmentPhonemes = (Vec<(String, [i64; 3])>, &'static str);

#[cfg(not(feature = "japanese"))]
mod disabled {
    use crate::config::ModelConfig;
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::collections::HashMap;
    use std::path::Path;

    #[derive(Default)]
    pub(crate) struct Openjtalk;

    impl Openjtalk {
        pub(crate) fn load(
            _config: &ModelConfig,
            _config_path: &Path,
            _records_prosody: bool,
        ) -> DengjenResult<Self> {
            Ok(Self)
        }

        pub(crate) fn phonemize(
            &self,
            _text: &str,
            _phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<Phonemes> {
            Err(DengjenError::PhonemizationError(
                "Phonemization for phoneme_type `Openjtalk` requires the `japanese` feature"
                    .to_string(),
            ))
        }

        pub(crate) fn phonemize_segment(
            &self,
            _segment: &str,
            _phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<super::SegmentPhonemes> {
            Err(DengjenError::PhonemizationError(
                "Japanese phonemization for phoneme_type `Multilingual` requires the `japanese` feature"
                    .to_string(),
            ))
        }
    }
}
