//! Rules that hold across every mode and entry point.
//!
//! - RULE-156: a present but non-string `model_type` is `InvalidConfiguration`.
//! - RULE-036: one-shot, parallel and realtime modes share one shaping path.
//! - RULE-219: a realtime stream ends after its first error of any kind.
mod common;

use common::*;
use dengjen_tts::{detect_model_type, load_voice_with, read_model_type};
use proptest::prelude::*;

fn config_with(body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.json");
    std::fs::write(&path, body).expect("write config");
    (dir, path)
}

const NON_STRINGS: [&str; 5] = ["7", "null", "true", "[\"piper\"]", "{\"a\": 1}"];

fn assert_invalid(error: DengjenError) {
    assert!(
        matches!(&error, DengjenError::InvalidConfiguration(m) if m.contains("model_type")),
        "got {error:?}"
    );
}

#[test]
fn rule156_detect_rejects_a_non_string_model_type() {
    for value in NON_STRINGS {
        let (_dir, path) = config_with(&format!("{{\"model_type\": {value}}}"));
        assert_invalid(expect_err(detect_model_type(&path)));
    }
}

#[test]
fn rule156_read_model_type_rejects_a_non_string_model_type() {
    for value in NON_STRINGS {
        let (_dir, path) = config_with(&format!("{{\"model_type\": {value}}}"));
        assert_invalid(expect_err(read_model_type(&path)));
    }
}

#[test]
fn rule156_load_voice_with_rejects_a_non_string_model_type_without_calling_the_loader() {
    for value in NON_STRINGS {
        let (_dir, path) = config_with(&format!("{{\"model_type\": {value}}}"));
        let mut called = false;
        let result = load_voice_with(&path, |_, _| {
            called = true;
            Err(DengjenError::OperationError("loader".to_string()))
        });
        assert_invalid(expect_err(result));
        assert!(!called, "loader called for {value}");
    }
}

fn rt(body: Vec<f32>, chunk: usize, rate: usize, channels: usize) -> (Items, Items) {
    let sentence = |b: &Vec<f32>| Sentence::audio(b.clone());
    let (s, _) = Fake::new(vec![sentence(&body)])
        .with_format(rate, channels)
        .synth();
    (lazy(&s, None), realtime(&s, None, chunk))
}

fn same_as_one_shot(body: Vec<f32>, chunk: usize, rate: usize, channels: usize) {
    let (one_shot, streamed) = rt(body, chunk, rate, channels);
    assert_eq!(flat(&streamed), flat(&one_shot));
}

#[test]
fn rule036_a_quiet_tail_spanning_several_chunks_is_trimmed_like_one_shot() {
    let body = [loud(100), quiet(40)].concat();
    let (one_shot, _) = rt(body.clone(), 30, 1000, 1);
    assert_eq!(flat(&one_shot).len(), 100);
    same_as_one_shot(body, 30, 1000, 1);
}

#[test]
fn rule036_a_quiet_pause_inside_the_sentence_is_kept() {
    let body = [loud(50), quiet(30), loud(50), quiet(20)].concat();
    let (one_shot, _) = rt(body.clone(), 25, 1000, 1);
    assert_eq!(flat(&one_shot).len(), 130);
    same_as_one_shot(body, 25, 1000, 1);
}

#[test]
fn rule036_a_sentence_shorter_than_the_fade_matches_one_shot() {
    same_as_one_shot(vec![0.5, 0.5, 0.5], 1, 1000, 1);
}

#[test]
fn rule036_stereo_sentences_match_one_shot() {
    let body = [loud(120), quiet(40)].concat();
    same_as_one_shot(body, 14, 1000, 2);
}

#[test]
fn rule036_an_all_quiet_sentence_gives_no_audio_and_no_error_in_both() {
    let (one_shot, streamed) = rt(quiet(50), 10, 1000, 1);
    assert!(flat(&one_shot).is_empty());
    assert!(flat(&streamed).is_empty());
}

#[test]
fn rule036_several_sentences_match_one_shot() {
    let sentences = vec![
        Sentence::audio([loud(60), quiet(20)].concat()),
        Sentence::audio([loud(40), quiet(5)].concat()),
        Sentence::audio(loud(33)),
    ];
    let (s, _) = Fake::new(sentences).with_format(1000, 1).synth();
    assert_eq!(flat(&realtime(&s, None, 17)), flat(&lazy(&s, None)));
}

#[test]
fn rule036_realtime_with_rate_pitch_volume_and_silence_matches_one_shot() {
    let body = [sine(1600, 16000), quiet(400)].concat();
    let (s, _) = Fake::new(vec![Sentence::audio(body)])
        .with_format(16000, 1)
        .synth();
    let config = cfg(Some(40), Some(80), Some(70), Some(100));
    let one_shot = flat(&lazy(&s, config.clone()));
    let streamed = flat(&realtime(&s, config, 500));
    assert_eq!(streamed, one_shot);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn rule036_any_chunking_gives_the_one_shot_samples(chunk in 1usize..80, tail in 0usize..60) {
        let body = [loud(100), quiet(tail)].concat();
        let (one_shot, streamed) = rt(body, chunk, 1000, 1);
        prop_assert_eq!(flat(&streamed), flat(&one_shot));
    }
}

fn assert_ends_at_first_error(items: &Items) {
    assert_eq!(err_count(items), 1, "{items:?}");
    assert!(
        items.last().is_some_and(Result::is_err),
        "the error must be the last item"
    );
}

fn assert_second_sentence_never_started(s: DengjenSpeechSynthesizer, state: &State) {
    drop(s);
    assert!(state.model_dropped.wait(), "the producer never finished");
    assert_eq!(state.streams().len(), 1, "sentence 1 must not start");
}

#[test]
fn rule219_a_chunk_error_ends_the_realtime_stream() {
    let chunks = vec![
        Chunk::Audio(loud(20)),
        Chunk::Fail("decode failed".to_string()),
        Chunk::Audio(loud(20)),
    ];
    let sentences = vec![
        Sentence::audio(loud(20)).with_chunks(chunks),
        Sentence::audio(loud(20)),
    ];
    let (s, state) = Fake::new(sentences).with_format(1000, 1).synth();
    let items = realtime(&s, None, 10);
    assert_ends_at_first_error(&items);
    assert_second_sentence_never_started(s, &state);
}

#[test]
fn rule219_audio_held_back_when_a_sentence_fails_is_dropped() {
    let chunks = vec![
        Chunk::Audio([loud(20), quiet(10)].concat()),
        Chunk::Fail("decode failed".to_string()),
    ];
    let (s, _) = Fake::new(vec![Sentence::audio(loud(20)).with_chunks(chunks)])
        .with_format(1000, 1)
        .synth();
    let items = realtime(&s, None, 10);
    assert_ends_at_first_error(&items);
    assert_eq!(before_first_err(&items), loud(15), "5 ms held, not faded");
}

#[test]
fn rule219_a_shaper_error_ends_the_realtime_stream() {
    let sentences = vec![Sentence::audio(vec![0.25]), Sentence::audio(loud(20))];
    let (s, state) = Fake::new(sentences).with_format(22050, 1).synth();
    let items = realtime(&s, cfg(Some(100), None, None, None), 10);
    assert_ends_at_first_error(&items);
    assert_second_sentence_never_started(s, &state);
}

#[test]
fn rule219_a_silence_error_ends_the_realtime_stream() {
    let sentences = vec![Sentence::audio(loud(20)), Sentence::audio(loud(20))];
    let (s, state) = Fake::new(sentences).with_format(1000, 1).synth();
    let items = realtime(&s, cfg(None, None, None, Some(60_001)), 10);
    assert_ends_at_first_error(&items);
    assert_second_sentence_never_started(s, &state);
}
