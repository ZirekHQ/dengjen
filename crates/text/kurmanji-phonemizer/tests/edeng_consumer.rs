//! The published eDeng pre-release returns the same sentence strings as this crate.
use dengjen_kurmanji_phonemizer::text_to_kurmanji_phonemes;
use edeng::{Input, Phonemizer, Sentence};

const GOLDEN: [&str; 4] = [
    include_str!("golden_words.tsv"),
    include_str!("golden_stress.tsv"),
    include_str!("golden_numbers.tsv"),
    include_str!("divergence.tsv"),
];

fn inputs() -> impl Iterator<Item = &'static str> {
    let rows = GOLDEN.iter().flat_map(|fixture| fixture.lines());
    rows.filter_map(|line| line.split_once('\t'))
        .map(|(input, _)| input)
}

fn edeng_sentences(engine: &Phonemizer, text: &str) -> Vec<String> {
    let read = engine.phonemize(&Input::text(text));
    read.sentences.iter().map(Sentence::text).collect()
}

#[test]
fn golden_inputs_give_the_same_sentences() {
    let engine = edeng_kmr::phonemizer().expect("the Kurmanji pack loads");
    let diffs: Vec<String> = inputs()
        .filter_map(|input| {
            let want = text_to_kurmanji_phonemes(input).unwrap().to_vec();
            let got = edeng_sentences(&engine, input);
            (got != want).then(|| format!("{input}: got {got:?} want {want:?}"))
        })
        .collect();
    assert!(diffs.is_empty(), "{} differ: {diffs:#?}", diffs.len());
}
