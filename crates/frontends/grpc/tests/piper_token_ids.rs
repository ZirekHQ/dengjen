//! The Piper encoding every Piper voice loaded over gRPC feeds to its model.
use dengjen_tts_piper::map_phonemes_to_ids;
use std::collections::HashMap;

const PAD: i64 = 0;
const BOS: i64 = 1;
const EOS: i64 = 2;

fn table(entries: &[(&str, i64)]) -> HashMap<String, Vec<i64>> {
    entries
        .iter()
        .map(|(symbol, id)| ((*symbol).to_string(), vec![*id]))
        .collect()
}

#[test]
fn rule002_phonemes_map_to_ids_framed_by_start_pad_and_end() {
    let map = table(&[("^", BOS), ("_", PAD), ("$", EOS), ("a", 14), ("b", 15)]);
    assert_eq!(
        map_phonemes_to_ids(&map, "ab", PAD, BOS, EOS),
        vec![1, 0, 14, 0, 15, 0, 2]
    );
}

#[test]
fn rule002_the_longest_table_entry_wins() {
    let map = table(&[("a", 14), ("ab", 20), ("b", 15)]);
    assert_eq!(
        map_phonemes_to_ids(&map, "abb", PAD, BOS, EOS),
        vec![1, 0, 20, 0, 15, 0, 2]
    );
}

#[test]
fn rule002_a_symbol_missing_from_the_table_is_dropped() {
    let map = table(&[("a", 14)]);
    assert_eq!(
        map_phonemes_to_ids(&map, "xa", PAD, BOS, EOS),
        vec![1, 0, 14, 0, 2]
    );
}

#[test]
fn rule002_empty_phonemes_give_only_the_frame() {
    assert_eq!(
        map_phonemes_to_ids(&table(&[("a", 14)]), "", PAD, BOS, EOS),
        vec![1, 0, 2]
    );
}
