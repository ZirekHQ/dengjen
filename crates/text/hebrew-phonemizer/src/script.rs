//! Hebrew code points shared by vowel restoration and sound conversion.

pub(crate) const ALEF: char = '\u{05D0}';
pub(crate) const TAV: char = '\u{05EA}';
pub(crate) const VAV: char = '\u{05D5}';
pub(crate) const YOD: char = '\u{05D9}';
pub(crate) const SHIN: char = '\u{05E9}';
pub(crate) const GERESH: char = '\u{05F3}';

pub(crate) const SHEVA: char = '\u{05B0}';
pub(crate) const HATAF_SEGOL: char = '\u{05B1}';
pub(crate) const HATAF_PATAH: char = '\u{05B2}';
pub(crate) const HATAF_QAMATS: char = '\u{05B3}';
pub(crate) const HIRIQ: char = '\u{05B4}';
pub(crate) const TSERE: char = '\u{05B5}';
pub(crate) const SEGOL: char = '\u{05B6}';
pub(crate) const PATAH: char = '\u{05B7}';
pub(crate) const QAMATS: char = '\u{05B8}';
pub(crate) const HOLAM: char = '\u{05B9}';
pub(crate) const QUBUTZ: char = '\u{05BB}';
pub(crate) const DAGESH: char = '\u{05BC}';
pub(crate) const RAFE: char = '\u{05BF}';
pub(crate) const SHIN_DOT: char = '\u{05C1}';
pub(crate) const SIN_DOT: char = '\u{05C2}';
pub(crate) const QAMATS_QATAN: char = '\u{05C7}';

pub(crate) fn is_letter(c: char) -> bool {
    (ALEF..=TAV).contains(&c)
}

/// A point or dot. Maqaf, paseq, sof pasuq and nun hafukha are punctuation.
pub(crate) fn is_point(c: char) -> bool {
    (SHEVA..=QAMATS_QATAN).contains(&c)
        && !matches!(c, '\u{05BE}' | '\u{05C0}' | '\u{05C3}' | '\u{05C6}')
}

/// A point that can carry a vowel, sheva included. Shuruk is written with a dagesh and is not
/// included.
pub(crate) fn is_vowel_point(c: char) -> bool {
    (SHEVA..=QUBUTZ).contains(&c) || c == QAMATS_QATAN
}

pub(crate) fn is_cantillation(c: char) -> bool {
    ('\u{0591}'..='\u{05AF}').contains(&c)
}
