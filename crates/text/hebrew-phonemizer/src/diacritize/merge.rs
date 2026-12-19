//! Adds predicted marks to the letters that can carry them.

use super::alphabet::{DAGESHES, NIQQUD, SIN_DOTS};
use crate::script::{RAFE, SHIN};

const TAKES_DAGESH: &str = "בגדהוזטיכלמנספצקשתךף";
const TAKES_NIQQUD: &str = "אבגדהוזחטיכלמנסעפצקרשתךן";

/// The predicted class of every letter, one list per model head.
pub(super) struct Predictions {
    pub niqqud: Vec<usize>,
    pub dagesh: Vec<usize>,
    pub sin: Vec<usize>,
}

pub(super) fn merge(letters: &[char], predictions: &Predictions) -> String {
    let heads = predictions
        .dagesh
        .iter()
        .zip(&predictions.sin)
        .zip(&predictions.niqqud);
    letters
        .iter()
        .zip(heads)
        .flat_map(|(&letter, ((&dagesh, &sin), &niqqud))| marked(letter, dagesh, sin, niqqud))
        .collect()
}

fn marked(letter: char, dagesh: usize, sin: usize, niqqud: usize) -> impl Iterator<Item = char> {
    let marks = [
        mark(TAKES_DAGESH.contains(letter), &DAGESHES, dagesh),
        mark(letter == SHIN, &SIN_DOTS, sin),
        mark(TAKES_NIQQUD.contains(letter), &NIQQUD, niqqud),
    ];
    std::iter::once(letter).chain(marks.into_iter().flatten())
}

fn mark(allowed: bool, classes: &[char], class: usize) -> Option<char> {
    let mark = classes.get(class.checked_sub(1)?).copied()?;
    (allowed && mark != RAFE).then_some(mark)
}
