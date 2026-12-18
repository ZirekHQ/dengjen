mod common;

use common::engine;

const SHIN: char = '\u{05E9}';

/// The `echo_next` model writes the input id of the following character as marks on the preceding
/// letter: a dagesh when `id / 3` is odd, a sin or shin dot from `id % 3`, and a niqqud from
/// `id / 6`.
fn marks_for(id: u32) -> String {
    let dagesh = if (id / 3) % 2 == 1 { "\u{05BC}" } else { "" };
    let sin = ["", "\u{05C1}", "\u{05C2}"][(id % 3) as usize];
    let niqqud = char::from_u32(0x05B0 + id / 6).expect("Hebrew point");
    format!("{dagesh}{sin}{niqqud}")
}

fn assert_ids(cases: &[(char, u32)]) {
    let echo = engine("echo_next");
    for &(c, id) in cases {
        let out = echo.diacritize(&format!("{SHIN}{c}")).expect("diacritize");
        assert_eq!(out, format!("{SHIN}{}{c}", marks_for(id)), "input {c:?}");
    }
}

#[test]
fn rule_051_ascii_digits_are_the_generic_digit() {
    assert_ids(&[('0', 3), ('5', 3), ('7', 3), ('9', 3)]);
}

#[test]
fn rule_051_punctuation_keeps_its_own_id() {
    assert_ids(&[
        (' ', 4),
        ('!', 5),
        ('"', 6),
        ('\'', 7),
        ('(', 8),
        (')', 9),
        (',', 10),
        ('-', 11),
        ('.', 12),
        (':', 13),
        (';', 14),
        ('?', 15),
    ]);
}

#[test]
fn rule_051_variants_are_unified() {
    assert_ids(&[
        ('\n', 4),
        ('\t', 4),
        ('\u{05BE}', 11),
        ('\u{2012}', 11),
        ('\u{2013}', 11),
        ('\u{2014}', 11),
        ('\u{2015}', 11),
        ('\u{2212}', 11),
        ('[', 8),
        (']', 9),
        ('\u{00B4}', 7),
        ('\u{2018}', 7),
        ('\u{2019}', 7),
        ('\u{201C}', 6),
        ('\u{201D}', 6),
        ('\u{05F4}', 6),
        ('\u{2026}', 10),
    ]);
}

#[test]
fn rule_051_yiddish_ligatures_are_h_and_unknown_characters_are_o() {
    assert_ids(&[
        ('\u{05F0}', 1),
        ('\u{05F1}', 1),
        ('\u{05F2}', 1),
        ('a', 2),
        ('H', 2),
        ('O', 2),
        ('中', 2),
        ('\u{0667}', 2),
        ('\u{05F3}', 2),
        ('\u{05C3}', 2),
        ('\u{0591}', 2),
    ]);
}

#[test]
fn rule_051_hebrew_letters_follow_the_punctuation_in_order() {
    let echo = engine("echo_next");
    for (offset, letter) in ('\u{05D0}'..='\u{05EA}').enumerate() {
        let out = echo
            .diacritize(&format!("{SHIN}{letter}"))
            .expect("diacritize");
        let expected = format!("{SHIN}{}{letter}", marks_for(16 + offset as u32));
        assert!(out.starts_with(&expected), "letter {letter:?} gave {out:?}");
    }
}

#[test]
fn rule_051_points_are_removed_before_the_model_reads_the_text() {
    let out = engine("echo_next").diacritize("\u{05E9}\u{05B8}\u{05BC}7");
    assert_eq!(out.expect("diacritize"), format!("{SHIN}{}7", marks_for(3)));
}
