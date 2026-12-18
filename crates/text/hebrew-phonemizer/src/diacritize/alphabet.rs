//! Model input ids and output classes. The order matches the Nakdimon model's input
//! vocabulary and output heads.

use crate::script::{is_letter, ALEF, DAGESH, RAFE, SHIN_DOT, SIN_DOT};

const LIGATURE_ID: u32 = 1;
const UNKNOWN_ID: u32 = 2;
const DIGIT_ID: u32 = 3;
const PUNCTUATION: &str = " !\"'(),-.:;?";
const FIRST_PUNCTUATION_ID: u32 = 4;
const FIRST_LETTER_ID: u32 = 16;

/// Class 0 of every head means "no mark"; these lists start at class 1. The model's table lists
/// patah twice.
pub(super) const NIQQUD: [char; 15] = [
    RAFE, '\u{05B0}', '\u{05B1}', '\u{05B2}', '\u{05B3}', '\u{05B4}', '\u{05B5}', '\u{05B6}',
    '\u{05B7}', '\u{05B8}', '\u{05B9}', '\u{05BA}', '\u{05BB}', '\u{05BC}', '\u{05B7}',
];
pub(super) const DAGESHES: [char; 2] = [RAFE, DAGESH];
pub(super) const SIN_DOTS: [char; 3] = [RAFE, SHIN_DOT, SIN_DOT];

pub(super) fn input_id(c: char) -> u32 {
    match c {
        c if is_letter(c) => FIRST_LETTER_ID + (u32::from(c) - u32::from(ALEF)),
        '\u{05F0}'..='\u{05F2}' => LIGATURE_ID,
        '0'..='9' => DIGIT_ID,
        c => punctuation_id(unify(c)).unwrap_or(UNKNOWN_ID),
    }
}

fn punctuation_id(c: char) -> Option<u32> {
    (FIRST_PUNCTUATION_ID..)
        .zip(PUNCTUATION.chars())
        .find_map(|(id, mark)| (mark == c).then_some(id))
}

fn unify(c: char) -> char {
    match c {
        '\n' | '\t' => ' ',
        '\u{05BE}' | '\u{2012}'..='\u{2015}' | '\u{2212}' => '-',
        '[' => '(',
        ']' => ')',
        '\u{00B4}' | '\u{2018}' | '\u{2019}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{05F4}' => '"',
        '\u{2026}' => ',',
        other => other,
    }
}
