use crate::phonemize_common::*;
use serde_json::{json, Value};
use tracing_test::traced_test;

fn openjtalk(symbols: &[&str]) -> Model {
    openjtalk_on("synthetic_piper_batch.onnx", symbols)
}

fn openjtalk_on(fixture: &str, symbols: &[&str]) -> Model {
    let mut map = json!({"^": [1], "$": [2], "_": [3]});
    for (index, symbol) in symbols.iter().enumerate() {
        map[*symbol] = Value::from(vec![index + 10]);
    }
    let dir = voice_dir(fixture);
    let config = json!({"phoneme_type": "openjtalk", "phoneme_id_map": map});
    load_in(dir.path(), config).expect("voice must load")
}

fn speak(model: &Model, phonemes: &str) {
    let result = model.speak_one_sentence(phonemes.to_string());
    assert!(result.is_ok(), "{phonemes:?}: {:?}", result.err());
}

fn dropped(expected: usize) -> impl Fn(&[&str]) -> Result<(), String> {
    move |lines| {
        let dropped = lines.iter().filter(|l| l.contains("dropping a phoneme"));
        match dropped.count() {
            count if count == expected => Ok(()),
            count => Err(format!("{count} dropped, expected {expected}")),
        }
    }
}

#[traced_test]
#[test]
fn rule026_missing_symbols_use_their_substitutes_without_a_warning() {
    let model = openjtalk(&["N", "?", "a", "i", "u", "e", "o"]);
    speak(&model, "^\u{e019}\u{e01a}\u{e01b}\u{e01c}AIUEO$");
    for ending in ["\u{e016}", "\u{e017}", "\u{e018}", "?"] {
        speak(&model, &format!("^a{ending}"));
    }
    speak(&openjtalk(&["a"]), "^a\u{e016}");
    speak(&openjtalk(&["a"]), "^a?");
    logs_assert(dropped(0));
}

#[traced_test]
#[test]
fn rule026_unencodable_symbols_are_dropped_with_one_warning_each() {
    let model = openjtalk(&["a"]);
    speak(&model, "^ak\u{e019}A[$");
    logs_assert(dropped(3));
    assert!(logs_contain("\\u{6b}"));
}

#[traced_test]
#[test]
fn rule026_inline_prosody_is_stripped_before_encoding() {
    speak(&openjtalk(&["a"]), "^a$\t0,0,0;1,2,3;0,0,0");
    logs_assert(dropped(0));
}

#[test]
fn rule026_malformed_inline_prosody_fails_a_voice_that_takes_prosody() {
    let model = openjtalk_on("synthetic_piper_plus.onnx", &["a"]);
    for trailer in ["", "0,1", "0,1,2,3", "x,1,2"] {
        let error = model
            .speak_one_sentence(format!("^a$\t{trailer}"))
            .err()
            .unwrap_or_else(|| panic!("trailer {trailer:?} must fail"));
        assert_phonemization_error(&error, "inline prosody");
    }
}

#[traced_test]
#[test]
fn rule026_a_voice_without_prosody_input_never_reads_the_trailer() {
    speak(&openjtalk(&["a"]), "^a$\tx,1,2");
    logs_assert(dropped(0));
}
