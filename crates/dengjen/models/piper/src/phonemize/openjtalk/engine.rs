//! The OpenJTalk engine and its dictionary.

use super::labels::labels_to_sentence_for_vocab;
use super::numbers::normalize_numbers_and_currency;
use super::prosody::format_sentence_output;
use super::sentences::{
    question_type, require_spoken_sentence, split_sentences, strip_control_chars,
};
use crate::config::{ModelConfig, MultilingualLanguage, PhonemeType};
use dengjen_tts_core::japanese::{
    catch_phonemization, unset_dictionary_message, JapaneseTokenizer,
};
use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
use std::collections::HashMap;
use std::path::Path;

const SUBJECT: &str = "Japanese OpenJTalk voices";

fn strip_boundary_markers(sentence: &str, prosody: Vec<[i64; 3]>) -> Vec<(String, [i64; 3])> {
    let chars: Vec<char> = sentence.chars().collect();
    let drop_head = usize::from(chars.first() == Some(&'^'));
    let has_tail_eos = chars.len() > drop_head
        && chars
            .last()
            .is_some_and(|&c| matches!(c, '$' | '?' | '\u{E016}' | '\u{E017}' | '\u{E018}'));
    let keep_len = chars
        .len()
        .saturating_sub(drop_head)
        .saturating_sub(usize::from(has_tail_eos));
    chars
        .into_iter()
        .zip(prosody)
        .skip(drop_head)
        .take(keep_len)
        .map(|(ch, feat)| (ch.to_string(), feat))
        .collect()
}

fn voice_routes_to_japanese(config: &ModelConfig) -> DengjenResult<bool> {
    match config.effective_phoneme_type() {
        PhonemeType::Openjtalk => Ok(true),
        PhonemeType::Multilingual => {
            let (_, available) = config.multilingual_available_languages()?;
            Ok(available.contains(&MultilingualLanguage::Ja))
        }
        _ => Ok(false),
    }
}

#[derive(Default)]
enum DictionaryState {
    Loaded(Box<JapaneseTokenizer>),
    #[default]
    Unset,
}

#[derive(Default)]
pub(crate) struct Openjtalk {
    dict: DictionaryState,
    records_prosody: bool,
}

impl Openjtalk {
    pub(crate) fn load(
        config: &ModelConfig,
        _config_path: &Path,
        records_prosody: bool,
    ) -> DengjenResult<Self> {
        Self::load_with(config, records_prosody, || {
            JapaneseTokenizer::from_env(SUBJECT)
        })
    }

    fn load_with<F>(
        config: &ModelConfig,
        records_prosody: bool,
        load_dict: F,
    ) -> DengjenResult<Self>
    where
        F: FnOnce() -> DengjenResult<Option<JapaneseTokenizer>>,
    {
        if !voice_routes_to_japanese(config)? {
            return Ok(Self::default());
        }
        let dict = match load_dict()? {
            None => DictionaryState::Unset,
            Some(tokenizer) => DictionaryState::Loaded(Box::new(tokenizer)),
        };
        Ok(Self {
            dict,
            records_prosody,
        })
    }

    pub(crate) fn phonemize(
        &self,
        text: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Phonemes> {
        let DictionaryState::Loaded(tokenizer) = &self.dict else {
            return Err(DengjenError::PhonemizationError(unset_dictionary_message(
                SUBJECT,
            )));
        };
        let cleaned = strip_control_chars(text);
        let mut sentences = Vec::new();
        for part in split_sentences(&cleaned) {
            sentences.extend(self.phonemize_sentence(tokenizer, part, phoneme_id_map)?);
        }
        Ok(require_spoken_sentence(&cleaned, sentences)?.into())
    }

    pub(crate) fn phonemize_segment(
        &self,
        segment: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<super::SegmentPhonemes> {
        let DictionaryState::Loaded(tokenizer) = &self.dict else {
            return Err(DengjenError::PhonemizationError(unset_dictionary_message(
                SUBJECT,
            )));
        };
        let normalized = normalize_numbers_and_currency(segment);
        let spoken = catch_phonemization(|| {
            let labels = tokenizer.extract_fullcontext(&normalized)?;
            labels_to_sentence_for_vocab(&labels, segment, phoneme_id_map)
        })?;
        let eos_marker = question_type(segment);
        let Some((sentence, prosody)) = spoken else {
            return Ok((Vec::new(), eos_marker));
        };
        Ok((strip_boundary_markers(&sentence, prosody), eos_marker))
    }

    fn phonemize_sentence(
        &self,
        tokenizer: &JapaneseTokenizer,
        part: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Option<String>> {
        let normalized = normalize_numbers_and_currency(part);
        let spoken = catch_phonemization(|| {
            let labels = tokenizer.extract_fullcontext(&normalized)?;
            labels_to_sentence_for_vocab(&labels, part, phoneme_id_map)
        })?;
        if spoken.is_none() && part.chars().any(char::is_alphanumeric) {
            let chars = part.chars().count();
            tracing::warn!(
                target: "dengjen_tts_piper::phonemize::openjtalk::enabled",
                chars,
                "skipping a sentence that produced no phonemes"
            );
        }
        Ok(spoken.map(|(sentence, prosody)| {
            format_sentence_output(sentence, &prosody, self.records_prosody)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::prosody::split_inline_prosody;
    use super::super::test_vocab::v1_11_vocab;
    use super::*;
    use dengjen_tts_core::japanese::JAPANESE_DICT_ENV;

    #[test]
    fn invalid_japanese_dictionary_paths_name_the_env_variable() {
        let missing =
            JapaneseTokenizer::from_env_value(Some("/nonexistent/ja-dict".into()), SUBJECT)
                .err()
                .map(|e| e.to_string());
        assert!(missing
            .is_some_and(|m| m.contains(JAPANESE_DICT_ENV) && m.contains("/nonexistent/ja-dict")));

        let empty_dir = std::env::temp_dir().join(format!(
            "dengjen_piper_ja_dict_empty_dir_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&empty_dir).unwrap();
        let err = JapaneseTokenizer::from_env_value(Some(empty_dir.clone().into()), SUBJECT)
            .err()
            .map(|e| e.to_string());
        std::fs::remove_dir(&empty_dir).unwrap();
        assert!(err.is_some_and(|m| m.contains(JAPANESE_DICT_ENV)));
    }

    #[test]
    fn real_dictionary_phonemizes_through_production_openjtalk_engine() {
        if std::env::var_os(JAPANESE_DICT_ENV).is_none() {
            eprintln!("skipping: {JAPANESE_DICT_ENV} is not set");
            return;
        }
        let vocab = v1_11_vocab();
        let config = ModelConfig {
            phoneme_type: Some(PhonemeType::Openjtalk),
            phoneme_id_map: vocab.clone(),
            ..Default::default()
        };
        let plain_engine = Openjtalk::load(&config, Path::new("model.onnx.json"), false)
            .expect("DENGJEN_JA_DICT_DIR is set but Openjtalk::load failed");
        let prosody_engine = Openjtalk::load(&config, Path::new("model.onnx.json"), true)
            .expect("DENGJEN_JA_DICT_DIR is set but Openjtalk::load(records_prosody) failed");

        let strip_marks = |s: &str| -> String {
            s.chars()
                .filter(|&c| !matches!(c, '^' | '$' | '[' | ']' | '#' | '_'))
                .collect()
        };

        let neg_dec = plain_engine
            .phonemize("-12.5", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(!neg_dec.contains('\t'));
        assert!(
            strip_marks(&neg_dec).starts_with("mainas"),
            "expected minus reading in `-12.5`, got: {neg_dec}"
        );
        assert!(
            strip_marks(&neg_dec).contains("te\u{E01B}go"),
            "expected decimal point reading `てんご` in `-12.5`, got: {neg_dec}"
        );

        let leading_zero = plain_engine
            .phonemize("012", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(
            strip_marks(&leading_zero).starts_with("zero"),
            "expected leading-zero reading in `012`, got: {leading_zero}"
        );

        let yen_man = plain_engine
            .phonemize("¥100万", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(
            strip_marks(&yen_man).contains("\u{E012}akuma\u{E01C}e\u{E01C}"),
            "expected `ひゃくまんえん` reading in `¥100万`, got: {yen_man}"
        );

        let range = plain_engine
            .phonemize("3時－5時", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(
            !strip_marks(&range).contains("mainas"),
            "expected range `3時－5時` not to contain `マイナス`, got: {range}"
        );

        let tagged = prosody_engine
            .phonemize("こんにちは。", &vocab)
            .unwrap()
            .to_vec();
        assert_eq!(tagged.len(), 1);
        let (clean, rows) = split_inline_prosody(&tagged[0]);
        let rows = rows
            .unwrap()
            .expect("records_prosody=true should attach inline prosody rows");
        let ids = crate::encoding::encode_openjtalk(&vocab, &tagged[0], 1, 2);
        assert_eq!(clean.chars().count(), rows.len());
        assert_eq!(ids.len(), rows.len());
    }

    #[test]
    fn openjtalk_skips_dictionary_loading_for_non_japanese_multilingual_voices() {
        let en_only: ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language_id_map": {"en": 1},
                "piper_plus": {"language_id": 1},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        )
        .unwrap();
        assert!(Openjtalk::load_with(&en_only, false, || {
            Err(DengjenError::FailedToLoadResource("missing dict".into()))
        })
        .is_ok());

        let ja_capable: ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language_id_map": {"ja": 0, "en": 1},
                "piper_plus": {"language_id": 1},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        )
        .unwrap();
        assert!(matches!(
            Openjtalk::load_with(&ja_capable, false, || {
                Err(DengjenError::FailedToLoadResource("missing dict".into()))
            }),
            Err(DengjenError::FailedToLoadResource(_))
        ));
    }
}
