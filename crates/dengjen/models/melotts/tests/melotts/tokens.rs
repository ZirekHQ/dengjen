//! The `phone:tone` text format and its encoding to phone ids and tone ids.

use crate::audio::{echoed, speak, SCALES};
use crate::common::{Model, Voice};
use serde_json::{json, Value};

type Case = (&'static str, &'static [i64], &'static [i64]);

fn assert_encodes(model: &Model, cases: &[Case]) {
    for &(phonemes, ids, tones) in cases {
        let expected = echoed(ids, tones, 0, SCALES);
        assert_eq!(speak(model, phonemes), expected, "input {phonemes:?}");
    }
}

fn model_with(phones: Value) -> Model {
    Voice::new("echo").set("phone_id_map", phones).load()
}

#[test]
fn rule023_each_phone_has_its_tone_and_blanks_between() {
    assert_encodes(
        &Voice::new("echo").load(),
        &[
            ("a:1", &[1, 4, 3, 2], &[20, 21, 20, 20]),
            ("a:1\nb:2", &[1, 4, 3, 5, 3, 2], &[20, 21, 20, 22, 20, 20]),
            ("zhang:2", &[1, 8, 3, 9, 3, 2], &[20, 22, 20, 22, 20, 20]),
        ],
    );
}

#[test]
fn rule023_lines_split_at_the_last_colon_and_empty_lines_are_dropped() {
    assert_encodes(
        &Voice::new("echo").load(),
        &[
            (
                "\n\na:1\n\nb:2\n",
                &[1, 4, 3, 5, 3, 2],
                &[20, 21, 20, 22, 20, 20],
            ),
            ("a", &[1, 4, 3, 2], &[20, 20, 20, 20]),
            ("a:b:1", &[1, 4, 3, 5, 3, 2], &[20, 21, 20, 21, 20, 20]),
            (":1", &[1, 2], &[20, 20]),
            ("a:", &[1, 4, 3, 2], &[20, 20, 20, 20]),
        ],
    );
}

#[test]
fn rule023_an_unknown_tone_is_the_blank_tone() {
    assert_encodes(
        &Voice::new("echo").load(),
        &[
            ("a:9", &[1, 4, 3, 2], &[20; 4]),
            ("a:1\r", &[1, 4, 3, 2], &[20; 4]),
            ("a: 1", &[1, 4, 3, 2], &[20; 4]),
        ],
    );
}

#[test]
fn rule023_the_longest_symbol_wins_counted_in_characters() {
    assert_encodes(
        &Voice::new("echo").load(),
        &[
            ("abc:1", &[1, 6, 3, 2], &[20, 21, 20, 20]),
            (
                "abab:1",
                &[1, 4, 3, 5, 3, 4, 3, 5, 3, 2],
                &[20, 21, 20, 21, 20, 21, 20, 21, 20, 20],
            ),
            ("é中a:1", &[1, 7, 3, 4, 3, 2], &[20, 21, 20, 21, 20, 20]),
        ],
    );
}

#[test]
fn rule023_the_reserved_symbols_can_be_matched_in_the_text() {
    assert_encodes(
        &Voice::new("echo").load(),
        &[(
            "^_$:1",
            &[1, 1, 3, 3, 3, 2, 3, 2],
            &[20, 21, 20, 21, 20, 21, 20, 20],
        )],
    );
}

#[test]
fn rule215_unknown_symbols_are_dropped() {
    assert_encodes(
        &Voice::new("echo").load(),
        &[
            ("a!?a:1", &[1, 4, 3, 4, 3, 2], &[20, 21, 20, 21, 20, 20]),
            ("xyz:1", &[1, 2], &[20, 20]),
            ("A:1", &[1, 2], &[20, 20]),
        ],
    );
}

#[test]
fn rule023_an_empty_sentence_still_runs_the_network() {
    let cases: &[Case] = &[("", &[1, 2], &[20, 20]), ("\n\n", &[1, 2], &[20, 20])];
    assert_encodes(&Voice::new("echo").load(), cases);
}

#[test]
fn rule023_a_symbol_with_no_id_falls_through_to_a_shorter_one() {
    let model = model_with(json!({"^": [1], "$": [2], "_": [3], "ab": [], "a": [4]}));
    assert_encodes(&model, &[("ab", &[1, 4, 3, 2], &[20; 4])]);
}

#[test]
fn rule023_only_the_first_id_of_a_symbol_counts() {
    let model = model_with(json!({"^": [11, 12], "$": [13, 14], "_": [15, 16], "a": [17, 18]}));
    assert_encodes(&model, &[("a", &[11, 17, 15, 13], &[20; 4])]);
}

#[test]
fn rule112_missing_or_empty_reserved_symbols_are_id_zero() {
    for phones in [
        json!({"a": [4]}),
        json!({"a": [4], "^": [], "$": [], "_": []}),
    ] {
        assert_encodes(&model_with(phones), &[("a", &[0, 4, 0, 0], &[20; 4])]);
    }
}

#[test]
fn rule023_an_empty_phone_table_gives_only_start_and_end() {
    assert_encodes(&model_with(json!({})), &[("a", &[0, 0], &[20; 2])]);
}

#[test]
fn rule023_without_a_blank_tone_the_blank_tone_is_zero() {
    for tones in [json!({"1": 21}), json!({})] {
        let known = if tones == json!({}) { 0 } else { 21 };
        let model = Voice::new("echo").set("tone_id_map", tones).load();
        let expected = echoed(&[1, 4, 3, 2], &[0, known, 0, 0], 0, SCALES);
        assert_eq!(speak(&model, "a:1"), expected);
    }
}

#[test]
fn rule023_a_voice_without_a_tone_table_uses_tone_zero() {
    let model = Voice::new("echo").without("tone_id_map").load();
    assert_eq!(
        speak(&model, "a:1"),
        echoed(&[1, 4, 3, 2], &[0; 4], 0, SCALES)
    );
}
