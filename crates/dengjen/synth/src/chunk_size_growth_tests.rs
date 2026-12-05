use super::*;

#[test]
fn first_sentence_uses_base_chunk_size_unmodified() {
    assert_eq!(RealtimeSpeechStream::next_chunk_size(72, 0), 72);
}

#[test]
fn ramps_additively_up_to_the_cap() {
    assert_eq!(RealtimeSpeechStream::next_chunk_size(72, 0), 72);
    assert_eq!(RealtimeSpeechStream::next_chunk_size(72, 1), 144);
    assert_eq!(RealtimeSpeechStream::next_chunk_size(72, 2), 216);
    assert_eq!(RealtimeSpeechStream::next_chunk_size(72, 3), 288);
    assert_eq!(RealtimeSpeechStream::next_chunk_size(72, 4), 360);
}

#[test]
fn plateaus_after_the_ramp_cap_instead_of_continuing_to_grow() {
    let at_cap = RealtimeSpeechStream::next_chunk_size(72, 4);
    let well_past_cap = RealtimeSpeechStream::next_chunk_size(72, 50);
    assert_eq!(
        at_cap, well_past_cap,
        "growth must stop increasing once sentences_seen exceeds the ramp cap"
    );
}

#[test]
fn result_is_clamped_to_max_chunk_size() {
    assert_eq!(
        RealtimeSpeechStream::next_chunk_size(300_000, 4),
        MAX_STREAM_CHUNK_SIZE,
        "300_000 * 5 = 1_500_000 must be clamped down to MAX_STREAM_CHUNK_SIZE"
    );
}

#[test]
fn never_overflows_or_panics_on_pathological_inputs() {
    let result = RealtimeSpeechStream::next_chunk_size(usize::MAX, usize::MAX);
    assert_eq!(result, MAX_STREAM_CHUNK_SIZE);
}

#[test]
fn growth_never_decreases_across_a_multi_sentence_stream_issue_28_regression() {
    let sizes: Vec<usize> = (0..20)
        .map(|sentences_seen| RealtimeSpeechStream::next_chunk_size(72, sentences_seen))
        .collect();
    for window in sizes.windows(2) {
        assert!(
            window[1] >= window[0],
            "chunk_size must never decrease between sentences, got {sizes:?}"
        );
    }
}
