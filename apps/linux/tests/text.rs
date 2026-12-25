// Character offsets, the start sentence and the Previous/Next target.
use dengjen_app::{sentences, Sentence};
use dengjen_gtk::text::{char_offset, skip_target, start_index};

// The highlight converts byte offsets to characters.
#[test]
fn char_offset_counts_characters_not_bytes() {
    let text = "Çawa yî? Baş im.";
    assert_eq!(text.len(), 19);
    assert_eq!(char_offset(text, 0), 0);
    assert_eq!(char_offset(text, "Çawa".len()), 4);
    assert_eq!(char_offset(text, "Çawa yî".len()), 7);
    assert_eq!(char_offset(text, text.len()), 16);
}

#[test]
fn char_offset_inside_a_multibyte_char_is_zero() {
    let text = "Çawa yî? Baş im.";
    assert_eq!(char_offset(text, 1), 0);
    assert_eq!(char_offset("a😀b", 2), 0);
    assert_eq!(char_offset("a😀b", 5), 2);
}

#[test]
fn char_offset_past_the_end_is_zero() {
    assert_eq!(char_offset("abc", 3), 3);
    assert_eq!(char_offset("abc", 4), 0);
    assert_eq!(char_offset("", 0), 0);
    assert_eq!(char_offset("", 1), 0);
}

#[test]
fn start_index_picks_the_sentence_holding_the_caret() {
    let text = "Rojbaş. Çawa yî? Ez baş im.";
    let found = sentences(text);
    assert_eq!(found.len(), 3);
    assert_eq!(start_index(text, &found, 0), 0);
    assert_eq!(start_index(text, &found, 6), 0);
    assert_eq!(start_index(text, &found, 10), 1);
    assert_eq!(start_index(text, &found, 20), 2);
}

#[test]
fn start_index_after_a_sentence_end_moves_to_the_next_sentence() {
    let text = "Rojbaş. Çawa yî? Ez baş im.";
    let found = sentences(text);
    assert_eq!(start_index(text, &found, 7), 1);
}

#[test]
fn start_index_with_the_caret_past_the_last_sentence_is_zero() {
    let text = "Rojbaş. Çawa yî? Ez baş im.";
    let found = sentences(text);
    assert_eq!(start_index(text, &found, 27), 0);
    assert_eq!(start_index(text, &found, 100), 0);
}

#[test]
fn start_index_without_sentences_is_zero() {
    assert_eq!(start_index("", &[], 0), 0);
    assert_eq!(start_index("   ", &[], 2), 0);
}

// The caret counts chars but sentence ranges count UTF-16 units.
#[test]
fn start_index_counts_a_surrogate_pair_as_two_utf16_units() {
    let text = "😀 Yek. Du.";
    let found = [
        Sentence {
            bytes: 0..9,
            utf16: 0..7,
        },
        Sentence {
            bytes: 10..13,
            utf16: 8..11,
        },
    ];
    assert_eq!(start_index(text, &found, 5), 0);
    assert_eq!(start_index(text, &found, 6), 1);
    assert_eq!(start_index(text, &found, 7), 1);
    assert_eq!(start_index(text, &found, 9), 1);
    assert_eq!(start_index(text, &found, 10), 0);
}

#[test]
fn start_index_with_several_emoji_before_the_caret() {
    let text = "😀😀😀 A. B.";
    let found = [
        Sentence {
            bytes: 0..15,
            utf16: 0..9,
        },
        Sentence {
            bytes: 16..18,
            utf16: 10..12,
        },
    ];
    assert_eq!(start_index(text, &found, 3), 0);
    assert_eq!(start_index(text, &found, 4), 0);
    // Caret 5 is 8 UTF-16 units, still inside sentence 0.
    assert_eq!(start_index(text, &found, 5), 0);
    assert_eq!(start_index(text, &found, 9), 0);
}

#[test]
fn skip_target_with_no_current_sentence_starts_from_zero() {
    assert_eq!(skip_target(None, 1, 5), Some(1));
    assert_eq!(skip_target(None, -1, 5), Some(0));
    assert_eq!(skip_target(None, 0, 5), Some(0));
}

#[test]
fn skip_target_moves_by_delta_inside_the_range() {
    assert_eq!(skip_target(Some(2), 1, 5), Some(3));
    assert_eq!(skip_target(Some(2), -1, 5), Some(1));
    assert_eq!(skip_target(Some(2), 0, 5), Some(2));
    assert_eq!(skip_target(Some(1), 3, 5), Some(4));
}

#[test]
fn next_past_the_last_sentence_does_nothing() {
    assert_eq!(skip_target(Some(4), 1, 5), None);
    assert_eq!(skip_target(Some(3), 100, 5), None);
    assert_eq!(skip_target(Some(3), isize::MAX, 5), None);
    assert_eq!(skip_target(Some(usize::MAX), 1, 5), None);
}

#[test]
fn previous_stops_at_the_first_sentence() {
    assert_eq!(skip_target(Some(0), -1, 5), Some(0));
    assert_eq!(skip_target(Some(3), -10, 5), Some(0));
    assert_eq!(skip_target(Some(3), isize::MIN, 5), Some(0));
}

#[test]
fn skip_target_clamps_a_current_index_beyond_the_count() {
    assert_eq!(skip_target(Some(9), 0, 5), Some(4));
    assert_eq!(skip_target(Some(9), -1, 5), Some(4));
}

#[test]
fn skip_target_with_one_sentence() {
    assert_eq!(skip_target(Some(0), 1, 1), None);
    assert_eq!(skip_target(None, 5, 1), None);
    assert_eq!(skip_target(Some(0), -1, 1), Some(0));
}

#[test]
fn skip_target_with_no_sentences_does_nothing() {
    assert_eq!(skip_target(None, 1, 0), None);
    assert_eq!(skip_target(Some(0), 1, 0), None);
    assert_eq!(skip_target(Some(3), -1, 0), None);
}
