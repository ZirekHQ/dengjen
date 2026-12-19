//! Letter sounds.

use super::glyph::Glyph;
use crate::script::{DAGESH, SHIN_DOT, SIN_DOT};

pub(super) const GLOTTAL_STOP: char = 'ʔ';

/// The sound of `glyph`, or `None` for a silent or non-Hebrew letter.
pub(super) fn consonant(glyph: &Glyph, is_final: bool) -> Option<&'static str> {
    let dagesh = glyph.has(DAGESH);
    let pick = |with, without| Some(if dagesh { with } else { without });
    match glyph.letter {
        letter if glyph.geresh => affricate(letter),
        'ה' if is_final && !dagesh => None,
        'ב' => pick("b", "v"),
        'כ' | 'ך' => pick("k", "χ"),
        'פ' | 'ף' => pick("p", "f"),
        'ש' if glyph.has(SIN_DOT) && !glyph.has(SHIN_DOT) => Some("s"),
        'ש' => Some("ʃ"),
        other => plain(other),
    }
}

fn affricate(letter: char) -> Option<&'static str> {
    match letter {
        'ג' => Some("dʒ"),
        'ז' => Some("ʒ"),
        'צ' => Some("tʃ"),
        _ => None,
    }
}

/// Letters whose sound no point changes.
const PLAIN: [(&str, &str); 16] = [
    ("אע", "ʔ"),
    ("ג", "g"),
    ("ד", "d"),
    ("ה", "h"),
    ("ו", "v"),
    ("ז", "z"),
    ("ח", "χ"),
    ("טת", "t"),
    ("י", "j"),
    ("ל", "l"),
    ("מם", "m"),
    ("נן", "n"),
    ("ס", "s"),
    ("צץ", "ts"),
    ("ק", "k"),
    ("ר", "ʁ"),
];

fn plain(letter: char) -> Option<&'static str> {
    PLAIN
        .iter()
        .find_map(|&(letters, sound)| letters.contains(letter).then_some(sound))
}
