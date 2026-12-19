//! Builds syllables from letters and resolves sheva.

use super::consonant::{consonant, GLOTTAL_STOP};
use super::glyph::Glyph;
use super::vowel::{nucleus, Nucleus};
use crate::script::DAGESH;

#[derive(Debug, Default)]
pub(super) struct Syllable {
    pub onset: String,
    pub vowel: char,
    pub coda: String,
}

struct Sheva {
    dagesh: bool,
    glottal_stop: bool,
}

impl Sheva {
    fn new(glyph: &Glyph, sound: Option<&str>) -> Self {
        Self {
            dagesh: glyph.has(DAGESH),
            glottal_stop: sound.is_some_and(|s| s.ends_with(GLOTTAL_STOP)),
        }
    }
}

/// A syllable and the sheva that may silence it. `sheva` is `None` when the syllable has none.
struct Draft {
    syllable: Syllable,
    sheva: Option<Sheva>,
}

#[derive(Default)]
struct Builder {
    drafts: Vec<Draft>,
    onset: String,
}

impl Builder {
    fn close(&mut self, vowel: char, sheva: Option<Sheva>) {
        let syllable = Syllable {
            onset: std::mem::take(&mut self.onset),
            vowel,
            coda: String::new(),
        };
        self.drafts.push(Draft { syllable, sheva });
    }

    fn add(&mut self, sound: Option<&str>) {
        self.onset.extend(sound);
    }

    /// Adds the sounds of `glyph` and returns the glyphs still to take from `after`. A shuruk
    /// or male holam closes its vowel without adding a sound. A yod after a hiriq is taken
    /// together with `glyph`.
    fn take<'a>(&mut self, glyph: &Glyph, after: &'a [Glyph]) -> &'a [Glyph] {
        let next = after.first();
        if glyph.is_shuruk() {
            self.close('u', None);
        } else if glyph.takes_yod(next) {
            self.add(consonant(glyph, false));
            self.close('i', None);
            return after.get(1..).unwrap_or_default();
        } else if glyph.is_holam_male() {
            self.close('o', None);
        } else {
            self.letter(glyph, next.is_none());
        }
        after
    }

    fn letter(&mut self, glyph: &Glyph, is_final: bool) {
        let sound = consonant(glyph, is_final);
        self.add(sound);
        match nucleus(glyph) {
            Some(Nucleus::Vowel(vowel)) => self.close(vowel, None),
            Some(Nucleus::Sheva) => self.close('e', Some(Sheva::new(glyph, sound))),
            None => {}
        }
    }

    /// Consonants left after the last vowel end the last syllable. A word with no vowel yields
    /// no syllable, so its consonants are dropped.
    fn finish(mut self) -> Vec<Draft> {
        if let Some(last) = self.drafts.last_mut() {
            last.syllable.coda = self.onset;
        }
        self.drafts
    }
}

pub(super) fn syllables(glyphs: &[Glyph]) -> Vec<Syllable> {
    let mut builder = Builder::default();
    let mut rest = glyphs;
    while let Some((glyph, after)) = rest.split_first() {
        rest = builder.take(glyph, after);
    }
    resolve_sheva(builder.finish())
}

/// Moves the consonants of a silent sheva to the coda of `previous`. A silenced alef or ayin
/// adds no glottal stop.
fn silence(previous: &mut Syllable, syllable: &Syllable, sheva: &Sheva) {
    let mut onset = syllable.onset.as_str();
    if sheva.glottal_stop {
        onset = onset.strip_suffix(GLOTTAL_STOP).unwrap_or(onset);
    }
    previous.coda.push_str(onset);
    previous.coda.push_str(&syllable.coda);
}

/// A sheva sounds at word start, with dagesh, or after a silent sheva. A silent one hands its
/// consonants to the syllable before it.
fn resolve_sheva(drafts: Vec<Draft>) -> Vec<Syllable> {
    let mut resolved: Vec<Syllable> = Vec::new();
    let mut after_silent = false;
    for Draft { syllable, sheva } in drafts {
        let silent = sheva.filter(|s| !resolved.is_empty() && !s.dagesh && !after_silent);
        after_silent = silent.is_some();
        match (resolved.last_mut(), silent) {
            (Some(previous), Some(sheva)) => silence(previous, &syllable, &sheva),
            _ => resolved.push(syllable),
        }
    }
    resolved
}
