//! Japanese text to Kokoro phonemes with `jpreprocess`.

mod kana_table;
mod moras;
mod words;

use dengjen_tts_core::japanese::{
    catch_phonemization, unset_dictionary_message, JapaneseTokenizer,
};
use dengjen_tts_core::{DengjenError, DengjenResult};

const SUBJECT: &str = "Japanese presets";
const VOICE_PREFIX: char = 'j';
const SENTENCE_ENDS: [char; 6] = ['。', '！', '？', '!', '?', '\n'];

pub(crate) enum JapaneseDictionary {
    Loaded(Box<JapaneseTokenizer>),
    /// The environment names no dictionary, so phonemizing fails but the voice loads.
    Unset,
}

impl JapaneseDictionary {
    /// Loads the dictionary that the environment names, if one of `voices` is Japanese.
    pub(crate) fn for_voices(voices: &[String]) -> DengjenResult<Option<Self>> {
        voices
            .iter()
            .any(|voice| voice.starts_with(VOICE_PREFIX))
            .then(Self::from_env)
            .transpose()
    }

    fn from_env() -> DengjenResult<Self> {
        let tokenizer = JapaneseTokenizer::from_env(SUBJECT)?;
        Ok(tokenizer.map_or(Self::Unset, |loaded| Self::Loaded(Box::new(loaded))))
    }

    /// The Kokoro phonemes of `text`, one string per sentence that has any.
    pub(crate) fn phonemize(&self, text: &str) -> DengjenResult<Vec<String>> {
        let Self::Loaded(tokenizer) = self else {
            let message = unset_dictionary_message(SUBJECT);
            return Err(DengjenError::PhonemizationError(message));
        };
        split_sentences(text)
            .map(|sentence| catch_phonemization(|| phonemize_sentence(tokenizer, sentence)))
            .filter(|phonemes| !matches!(phonemes, Ok(text) if text.is_empty()))
            .collect()
    }
}

fn phonemize_sentence(tokenizer: &JapaneseTokenizer, sentence: &str) -> DengjenResult<String> {
    let words = tokenizer.extract_words(sentence)?;
    Ok(moras::fit_to_vocab(&words::phonemes(&words)))
}

fn split_sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive(SENTENCE_ENDS)
        .map(str::trim)
        .filter(|sentence| !sentence.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_end_after_a_terminator_or_a_newline() {
        let sentences: Vec<_> = split_sentences("はい。いいえ！\nそう？うん").collect();
        assert_eq!(sentences, ["はい。", "いいえ！", "そう？", "うん"]);
    }

    #[test]
    fn blank_text_has_no_sentence() {
        assert_eq!(split_sentences("  \n ").count(), 0);
    }

    #[test]
    fn an_unset_dictionary_is_a_phonemization_error() {
        let error = JapaneseDictionary::Unset.phonemize("はい").unwrap_err();
        let message = unset_dictionary_message(SUBJECT);
        assert!(
            matches!(&error, DengjenError::PhonemizationError(text) if *text == message),
            "{error:?}"
        );
    }

    fn all_table_symbols() -> std::collections::BTreeSet<char> {
        let kana: Vec<char> = ('\u{30A1}'..='\u{30F6}').chain(['ー']).collect();
        let singles = kana.iter().map(|c| c.to_string());
        let pairs = kana
            .iter()
            .flat_map(|a| kana.iter().map(move |b| format!("{a}{b}")));
        singles
            .chain(pairs)
            .filter_map(|mora| kana_table::mora_phonemes(&mora))
            .flat_map(|phonemes| moras::fit_to_vocab(phonemes).chars().collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn every_table_symbol_exists_in_the_kokoro_vocab() {
        let Some(path) = std::env::var_os("DENGJEN_KOKORO_VOCAB") else {
            println!("SKIP: DENGJEN_KOKORO_VOCAB is not set");
            return;
        };
        let vocab = crate::Vocab::load(std::path::Path::new(&path)).unwrap();
        let missing: Vec<char> = all_table_symbols()
            .into_iter()
            .filter(|c| vocab.tokenize(&c.to_string()).is_empty())
            .collect();
        assert!(
            missing.is_empty(),
            "symbols missing from the vocab: {missing:?}"
        );
    }

    #[test]
    fn the_symbol_collector_sees_the_special_misaki_symbols() {
        let symbols = all_table_symbols();
        assert!(symbols.contains(&'ɕ') && symbols.contains(&'ɴ') && symbols.contains(&'ː'));
    }
}
