use crate::common::{self, speak, Voice};
use dengjen_tts_core::ErrorCategory;
use dengjen_tts_piper::map_phonemes_to_ids;
use serde_json::json;
use std::collections::HashMap;
use tracing_test::traced_test;

fn table(entries: &[(&str, &[i64])]) -> HashMap<String, Vec<i64>> {
    entries
        .iter()
        .map(|(key, ids)| (key.to_string(), ids.to_vec()))
        .collect()
}

fn encode(entries: &[(&str, &[i64])], phonemes: &str) -> Vec<i64> {
    map_phonemes_to_ids(&table(entries), phonemes, 3, 1, 2)
}

/// The ids the model received, read back from `echo_basic`'s output.
fn model_ids(phoneme_type: &str, id_map: serde_json::Value, phonemes: &str) -> Vec<i64> {
    let voice = Voice::one_shot("echo_basic")
        .set("phoneme_type", json!(phoneme_type))
        .set("phoneme_id_map", id_map)
        .set("hebrew_model_path", json!("h.onnx"))
        .set("pinyin_model_dir", json!("g"));
    #[cfg(feature = "hebrew")]
    crate::phonemize_engines::hebrew::copy_model(&voice.dir.path().join("h.onnx"));
    #[cfg(feature = "pinyin")]
    crate::phonemize_engines::pinyin::write_g2pw(&voice.dir.path().join("g"));
    let output = speak(&voice.load(), phonemes);
    let count = output[0] as usize;
    output[1..=count].iter().map(|&id| id as i64).collect()
}

fn latin_map() -> serde_json::Value {
    json!({"_": [0], "^": [1], "$": [2], "a": [14], "b": [15]})
}

#[test]
fn rule002_frames_ids_with_bos_pad_and_eos() {
    let ids = encode(&[("a", &[14]), ("b", &[15])], "ab");
    assert_eq!(ids, [1, 3, 14, 3, 15, 3, 2]);
    assert_eq!(
        model_ids("text", latin_map(), "ab"),
        [1, 0, 14, 0, 15, 0, 2]
    );
}

#[test]
fn rule002_takes_the_longest_entry_first_and_only_its_first_id() {
    let entries: &[(&str, &[i64])] = &[("a", &[4]), ("ɪ", &[5]), ("aɪ", &[6, 7])];
    assert_eq!(encode(entries, "aɪa"), [1, 3, 6, 3, 4, 3, 2]);
}

#[test]
fn rule002_empty_text_is_only_the_frame() {
    assert_eq!(encode(&[("a", &[4])], ""), [1, 3, 2]);
}

#[test]
fn rule215_drops_unknown_symbols_without_an_error() {
    let ids = encode(&[("a", &[4]), ("b", &[5])], "azb");
    assert_eq!(ids, [1, 3, 4, 3, 5, 3, 2]);
    assert_eq!(model_ids("text", latin_map(), "zzz"), [1, 0, 2]);
}

#[test]
fn rule215_skips_an_entry_with_no_ids_and_matches_a_shorter_one() {
    let entries: &[(&str, &[i64])] = &[("a", &[4]), ("ab", &[]), ("b", &[])];
    assert_eq!(encode(entries, "ab"), [1, 3, 4, 3, 2]);
}

#[traced_test]
#[test]
fn rule215_dropping_a_symbol_logs_nothing() {
    assert_eq!(model_ids("text", latin_map(), "aqb").len(), 7);
    assert!(!logs_contain("dropping a phoneme"));
}

#[test]
fn rule002_pinyin_pads_only_after_tones_and_pauses_and_not_after_bos() {
    let id_map =
        json!({"_": [3], "^": [1], "$": [2], "n": [4], "i": [5], "3": [6], "，": [7], " ": [8]});
    let ids = model_ids("pinyin", id_map, "ni3， ni3");
    assert_eq!(ids, [1, 4, 5, 6, 3, 7, 3, 8, 3, 4, 5, 6, 3, 2]);
}

#[test]
fn rule002_hebrew_and_kurmanji_use_the_padded_layout() {
    for phoneme_type in ["hebrew", "kurmanji"] {
        let ids = model_ids(phoneme_type, latin_map(), "a");
        assert_eq!(ids, [1, 0, 14, 0, 2], "{phoneme_type}");
    }
}

fn japanese_map() -> serde_json::Value {
    json!({
        "_": [3], "^": [1], "$": [2], "a": [4], "i": [5], "u": [6], "e": [7], "o": [8], "N": [9],
        "?": [10]
    })
}

#[test]
fn rule026_openjtalk_has_no_padding_and_adds_missing_frame_tokens() {
    assert_eq!(model_ids("openjtalk", japanese_map(), "ai"), [1, 4, 5, 2]);
}

#[test]
fn rule026_openjtalk_does_not_double_frame_tokens_already_present() {
    assert_eq!(model_ids("openjtalk", japanese_map(), "^a$"), [1, 4, 2]);
    assert_eq!(model_ids("openjtalk", japanese_map(), "^a?"), [1, 4, 10]);
}

#[test]
fn rule026_openjtalk_substitutes_nasals_questions_and_devoiced_vowels() {
    let ids = model_ids("openjtalk", japanese_map(), "\u{E019}\u{E01C}AIUEO\u{E016}");
    assert_eq!(ids, [1, 9, 9, 4, 5, 6, 7, 8, 10]);
}

#[traced_test]
#[test]
fn rule026_openjtalk_drops_an_unknown_symbol_with_a_warning() {
    assert_eq!(model_ids("openjtalk", japanese_map(), "azi"), [1, 4, 5, 2]);
    assert!(logs_contain("dropping a phoneme"));
}

#[test]
fn rule112_a_missing_frame_token_loads_and_fails_only_at_synthesis() {
    for token in ["_", "^", "$"] {
        let mut id_map = latin_map();
        id_map.as_object_mut().unwrap().remove(token);
        let model = Voice::one_shot("echo_basic")
            .set("phoneme_id_map", id_map)
            .load();
        let error = model.speak_one_sentence("a".to_string()).err().unwrap();
        let part = format!("required token `{token}`");
        common::assert_error(&error, ErrorCategory::InvalidConfiguration, &part);
    }
}

#[test]
fn rule112_an_empty_id_list_counts_as_a_missing_token() {
    let id_map = json!({"_": [], "^": [1], "$": [2], "a": [4]});
    let model = Voice::one_shot("echo_basic")
        .set("phoneme_id_map", id_map)
        .load();
    let error = model.speak_batch(vec!["a".to_string()]).err().unwrap();
    common::assert_error(&error, ErrorCategory::InvalidConfiguration, "`_`");
}

#[test]
fn multilingual_encoding_preserves_preframed_tokens_and_pads_unframed_raw_ipa() {
    let voice_for = |id_map: serde_json::Value| {
        Voice::one_shot("echo_basic")
            .set("phoneme_type", json!("multilingual"))
            .set("language", json!({"code": "en_US"}))
            .set("phoneme_id_map", id_map)
            .load()
    };
    let map = json!({
        "_": [0], "^": [1], "$": [2], "?": [3],
        "b": [10], "ˈ": [11], "ɔɪ": [12], "\u{E054}": [13]
    });
    let model = voice_for(map);
    let read_ids = |phonemes: &str| -> Vec<i64> {
        let out = speak(&model, phonemes);
        let n = out[0] as usize;
        out[1..=n].iter().map(|&v| v as i64).collect()
    };
    assert_eq!(
        read_ids("^_b_ˈ_\u{E062}_?"),
        vec![1, 0, 10, 0, 11, 0, 12, 0, 3]
    );
    assert_eq!(read_ids("tʃb"), vec![1, 0, 13, 0, 10, 0, 2]);
}
