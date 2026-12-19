//! A letter with its points.

use crate::script::{is_vowel_point, DAGESH, GERESH, HIRIQ, HOLAM, VAV, YOD};
use unicode_normalization::char::is_combining_mark;

#[derive(Debug, Clone)]
pub(super) struct Glyph {
    pub letter: char,
    /// Set when a geresh turns the letter into an affricate.
    pub geresh: bool,
    marks: Vec<char>,
}

impl Glyph {
    pub(super) fn has(&self, mark: char) -> bool {
        self.marks.contains(&mark)
    }

    /// A vav with a dagesh and no vowel point is the vowel `u`.
    pub(super) fn is_shuruk(&self) -> bool {
        self.letter == VAV && self.has(DAGESH) && super::vowel::nucleus(self).is_none()
    }

    /// A vav with a holam, no dagesh and no other vowel point is the vowel `o`.
    pub(super) fn is_holam_male(&self) -> bool {
        let other_vowel = self
            .marks
            .iter()
            .any(|&mark| mark != HOLAM && is_vowel_point(mark));
        self.letter == VAV && self.has(HOLAM) && !self.has(DAGESH) && !other_vowel
    }

    pub(super) fn takes_yod(&self, next: Option<&Glyph>) -> bool {
        self.has(HIRIQ)
            && next.is_some_and(|yod| yod.letter == YOD && super::vowel::nucleus(yod).is_none())
    }
}

/// Splits an NFC word at every character that is not a combining mark. Marks before the first
/// such character are dropped. A geresh after `ג`, `ז` or `צ` sets that letter's `geresh` flag
/// instead of starting a glyph.
pub(super) fn glyphs(word: &str) -> Vec<Glyph> {
    word.chars().fold(Vec::new(), |mut glyphs, c| {
        if is_combining_mark(c) {
            if let Some(last) = glyphs.last_mut() {
                last.marks.push(c);
            }
        } else if !absorb_geresh(glyphs.last_mut(), c) {
            glyphs.push(bare(c));
        }
        glyphs
    })
}

fn bare(letter: char) -> Glyph {
    Glyph {
        letter,
        geresh: false,
        marks: Vec::new(),
    }
}

fn absorb_geresh(previous: Option<&mut Glyph>, c: char) -> bool {
    let takes_geresh = |g: &&mut Glyph| !g.geresh && matches!(g.letter, 'ג' | 'ז' | 'צ');
    match previous.filter(takes_geresh) {
        Some(glyph) if c == GERESH => {
            glyph.geresh = true;
            true
        }
        _ => false,
    }
}
