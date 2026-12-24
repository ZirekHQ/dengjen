use crate::phonemize_common::*;

/// eSpeak's sentences for `text`, computed at call time and never recorded. Panics if eSpeak fails,
/// or if only one of `text` and the result is empty.
pub fn espeak_sentences(text: &str, voice: &str) -> Vec<String> {
    let phonemes = dengjen_phonemizer::phonemize(dengjen_phonemizer::Backend::Espeak, text, voice)
        .unwrap_or_else(|e| panic!("{text:?}: {e}"));
    assert_eq!(phonemes.sentences().is_empty(), text.is_empty(), "{text:?}");
    phonemes.sentences().to_vec()
}

pub fn assert_matches_espeak(model: &Model, voice: &str, texts: &[&str]) {
    for text in texts {
        let expected = espeak_sentences(text, voice);
        assert_eq!(sentences(model, text), expected, "input {text:?}");
    }
}
