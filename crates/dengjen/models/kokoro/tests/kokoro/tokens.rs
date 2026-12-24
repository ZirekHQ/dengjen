//! How phonemes become token ids and pieces of at most 510 tokens.

use crate::audio::{echoed, speak};
use crate::common::Voice;
use serde_json::json;

const A: i64 = 2;
const SPACE: i64 = 1;

fn spoken(phonemes: &str) -> Vec<f32> {
    speak(&Voice::new("echo", &["af_x"]).load(), phonemes)
}

fn pieces(parts: &[Vec<i64>]) -> Vec<f32> {
    parts.iter().flat_map(|part| echoed(part, 0)).collect()
}

fn ending_in_space(letters: usize) -> Vec<i64> {
    let mut piece = vec![A; letters];
    piece.push(SPACE);
    piece
}

#[test]
fn rule019_long_input_splits_after_the_last_space_and_the_space_stays_first() {
    let text = format!("{} {}", "a".repeat(499), "a".repeat(100));
    let expected = pieces(&[ending_in_space(499), vec![A; 100]]);
    assert_eq!(spoken(&text), expected);
}

#[test]
fn rule019_the_last_of_several_spaces_in_the_window_is_the_split() {
    let [first, second, third] = [100, 300, 200].map(|n| "a".repeat(n));
    let head = [ending_in_space(100), ending_in_space(300)].concat();
    let expected = pieces(&[head, vec![A; 200]]);
    assert_eq!(spoken(&format!("{first} {second} {third}")), expected);
}

#[test]
fn rule019_input_without_a_space_is_cut_at_510_tokens() {
    let expected = pieces(&[vec![A; 510], vec![A; 90]]);
    assert_eq!(spoken(&"a".repeat(600)), expected);
}

#[test]
fn rule019_510_tokens_are_one_piece() {
    let audio = spoken(&"a".repeat(510));
    assert_eq!(audio, echoed(&[A; 510], 0));
    assert_eq!(audio.len(), 515);
}

#[test]
fn rule019_511_tokens_are_two_pieces() {
    let expected = pieces(&[vec![A; 510], vec![A]]);
    assert_eq!(spoken(&"a".repeat(511)), expected);
}

#[test]
fn rule019_1021_tokens_are_three_pieces() {
    let expected = pieces(&[vec![A; 510], vec![A; 510], vec![A]]);
    assert_eq!(spoken(&"a".repeat(1021)), expected);
}

#[test]
fn rule019_the_audio_of_the_pieces_follows_the_input_order() {
    let text = format!("{}{}", "a".repeat(510), "c".repeat(20));
    let expected = pieces(&[vec![A; 510], vec![5; 20]]);
    assert_eq!(spoken(&text), expected);
}

#[test]
fn rule019_a_space_just_after_the_window_starts_the_next_piece() {
    let text = format!("{} a", "a".repeat(510));
    let expected = pieces(&[vec![A; 510], vec![SPACE, A]]);
    assert_eq!(spoken(&text), expected);
}

#[test]
fn rule019_a_leading_space_becomes_a_piece_of_its_own() {
    let text = format!(" {}", "a".repeat(600));
    let expected = pieces(&[vec![SPACE], vec![A; 510], vec![A; 90]]);
    assert_eq!(spoken(&text), expected);
}

#[test]
fn rule019_a_vocabulary_without_a_space_drops_spaces_and_cuts_at_510() {
    let voice = Voice::new("echo", &["af_x"]).vocab(json!({"$": 0, "a": 2}));
    let text = format!("{} {}", "a".repeat(400), "a".repeat(200));
    let expected = pieces(&[vec![A; 510], vec![A; 90]]);
    assert_eq!(speak(&voice.load(), &text), expected);
}

#[test]
fn rule215_the_longest_symbol_wins() {
    assert_eq!(spoken("aab"), echoed(&[A, 4], 0));
    assert_eq!(spoken("abab b"), echoed(&[4, 4, SPACE, 3], 0));
}

#[test]
fn rule215_unknown_symbols_are_dropped_without_an_error() {
    assert_eq!(spoken("aXbé!c"), echoed(&[A, 3, 5], 0));
}

#[test]
fn rule215_empty_text_still_runs_the_network_on_the_boundary_tokens() {
    assert_eq!(spoken(""), [0.0, 0.0, 1.0, 1.0, 1.0]);
}

#[test]
fn rule215_text_of_only_unknown_symbols_sounds_like_empty_text() {
    assert_eq!(spoken("xyz!?"), [0.0, 0.0, 1.0, 1.0, 1.0]);
}

#[test]
fn rule019_the_boundary_id_is_the_dollar_entry_of_the_vocabulary() {
    let voice = Voice::new("echo", &["af_x"]).vocab(json!({"$": 7, "a": 2}));
    assert_eq!(speak(&voice.load(), "a"), [7.0, 2.0, 7.0, 2.0, 2.0, 1.0]);
}
