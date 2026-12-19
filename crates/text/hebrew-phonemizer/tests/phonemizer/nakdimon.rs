use crate::common::{self, engine, fixture, message};
use dengjen_hebrew_phonemizer::{create_nakdimon_engine, num_classes};
use ort::value::Shape;

fn diacritize(model: &str, text: &str) -> String {
    engine(model).diacritize(text).expect("diacritize")
}

fn failure(model: &str, text: &str) -> String {
    message(engine(model).diacritize(text).unwrap_err())
}

/// Asserts the marks each letter receives when every head predicts a mark everywhere.
fn assert_every_mark(cases: &[(&str, &str)]) {
    let engine = engine("every_mark");
    for (letters, marks) in cases {
        for letter in letters.chars() {
            let out = engine.diacritize(&letter.to_string()).expect("diacritize");
            assert_eq!(out, format!("{letter}{marks}"), "letter {letter:?}");
        }
    }
}

#[test]
fn rule_006_marks_are_added_only_to_letters_that_carry_them() {
    assert_every_mark(&[
        ("בגדהוזטיכךלמנספצקת", "\u{05BC}\u{05B7}"),
        ("ש", "\u{05BC}\u{05C2}\u{05B7}"),
        ("אחער\u{05DF}", "\u{05B7}"),
        ("\u{05E3}", "\u{05BC}"),
        ("\u{05DD}\u{05E5}", ""),
        ("a7 .\u{05BE}\u{05F3}", ""),
    ]);
}

#[test]
fn rule_006_class_zero_adds_nothing() {
    assert_eq!(diacritize("none", "שדג 1"), "שדג 1");
}

#[test]
fn rule_006_rafe_is_removed() {
    assert_eq!(diacritize("rafe", "שדג"), "שדג");
}

#[test]
fn rule_006_rafe_already_in_the_input_is_removed() {
    assert_eq!(diacritize("none", "ד\u{05BF}ג"), "דג");
}

#[test]
fn rule_006_existing_points_are_replaced_by_the_prediction() {
    assert_eq!(
        diacritize("patah", "\u{05D3}\u{05B4}\u{05D2}"),
        "\u{05D3}\u{05B7}\u{05D2}\u{05B7}"
    );
}

#[test]
fn rule_006_tied_scores_take_the_last_class() {
    assert_eq!(diacritize("tie", "ש"), "\u{05E9}\u{05BC}\u{05C2}\u{05B7}");
}

#[test]
fn rule_006_empty_and_point_only_text_returns_empty_without_the_model() {
    assert_eq!(diacritize("rank_2", ""), "");
    assert_eq!(diacritize("rank_2", "\u{05B7}\u{05BC}"), "");
}

#[test]
fn rule_006_filtered_dagesh_does_not_make_resh_sheva_vocal() {
    let engine = engine("sheva_dagesh");
    assert_eq!(common::sentences(&engine, "דרג"), ["deʁgˈe"]);
}

#[test]
fn rule_141_num_classes_accepts_the_expected_shape() {
    assert_eq!(num_classes(&Shape::new([1, 10, 16]), 10, 16).unwrap(), 16);
}

#[test]
fn rule_141_num_classes_rejects_each_bad_dimension_with_its_message() {
    let cases: [(&[i64], &str); 6] = [
        (&[10, 16], "expected a rank-3 output tensor, got shape"),
        (
            &[1, 10, 16, 1],
            "expected a rank-3 output tensor, got shape",
        ),
        (&[2, 10, 16], "expected batch size 1, model produced shape"),
        (
            &[1, 9, 16],
            "expected output sequence length 10, model produced shape",
        ),
        (
            &[1, 10, -1],
            "expected a non-negative class dimension, model produced shape",
        ),
        (&[1, 10, 15], "expected 16 classes, model produced shape"),
    ];
    for (dims, reason) in cases {
        let shape = Shape::new(dims.iter().copied());
        let error = message(num_classes(&shape, 10, 16).unwrap_err());
        assert_eq!(
            error,
            format!("Nakdimon inference failed: {reason} {shape:?}")
        );
    }
}

#[test]
fn rule_141_bad_model_outputs_are_rejected() {
    let cases = [
        (
            "rank_2",
            "expected a rank-3 output tensor, got shape [2, 16]",
        ),
        (
            "batch_2",
            "expected batch size 1, model produced shape [2, 2, 16]",
        ),
        (
            "niqqud_15_classes",
            "expected 16 classes, model produced shape [1, 2, 15]",
        ),
        (
            "dagesh_4_classes",
            "expected 3 classes, model produced shape [1, 2, 4]",
        ),
        (
            "sin_3_classes",
            "expected 4 classes, model produced shape [1, 2, 3]",
        ),
    ];
    for (model, reason) in cases {
        let expected = format!("Nakdimon inference failed: {reason}");
        assert_eq!(failure(model, "דג"), expected, "model {model}");
    }
}

#[test]
fn rule_141_output_length_must_match_the_input() {
    assert_eq!(
        failure("fixed_length_2", "דגב"),
        "Nakdimon inference failed: expected output sequence length 3, model produced shape [1, 2, 16]"
    );
}

#[test]
fn rule_141_fewer_than_three_outputs_is_an_error() {
    assert_eq!(
        failure("two_outputs", "דג"),
        "Nakdimon inference failed: expected 3 output tensors (niqqud, dagesh, sin), model produced 2"
    );
}

#[test]
fn rule_141_outputs_after_the_third_are_ignored() {
    assert_eq!(diacritize("four_outputs", "ד"), "\u{05D3}\u{05B7}");
}

#[test]
fn rule_141_non_float_output_is_an_error() {
    assert!(failure("int_output", "דג").starts_with("Nakdimon inference failed: "));
}

#[test]
fn rule_141_missing_model_file_is_a_session_error() {
    let result = create_nakdimon_engine(&fixture("does_not_exist"));
    let error = message(result.err().expect("must fail"));
    assert!(error.starts_with("Failed to initialize the Nakdimon inference session: "));
}
