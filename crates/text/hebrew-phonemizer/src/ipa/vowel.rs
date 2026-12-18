//! Vowel points.

use super::glyph::Glyph;
use crate::script::*;

/// What a point puts at the centre of a syllable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Nucleus {
    Vowel(char),
    /// Vocal or silent, decided by its position.
    Sheva,
}

/// The first entry in this list that the letter carries sets its vowel.
const POINTS: [(char, Nucleus); 12] = [
    (QAMATS_QATAN, Nucleus::Vowel('o')),
    (QUBUTZ, Nucleus::Vowel('u')),
    (HIRIQ, Nucleus::Vowel('i')),
    (TSERE, Nucleus::Vowel('e')),
    (SEGOL, Nucleus::Vowel('e')),
    (PATAH, Nucleus::Vowel('a')),
    (QAMATS, Nucleus::Vowel('a')),
    (HATAF_PATAH, Nucleus::Vowel('a')),
    (HATAF_SEGOL, Nucleus::Vowel('e')),
    (HATAF_QAMATS, Nucleus::Vowel('o')),
    (HOLAM, Nucleus::Vowel('o')),
    (SHEVA, Nucleus::Sheva),
];

pub(super) fn nucleus(glyph: &Glyph) -> Option<Nucleus> {
    POINTS
        .iter()
        .find_map(|&(point, nucleus)| glyph.has(point).then_some(nucleus))
}
