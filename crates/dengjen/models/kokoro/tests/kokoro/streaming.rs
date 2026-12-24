//! Streaming yields the one-shot audio in chunks of `chunk_len * 256` samples.

use crate::audio::speak;
use crate::common::{Model, Voice};
use dengjen_tts_core::{CancellationToken, DengjenError, ErrorCategory};
use serde_json::json;

const ZERO: &str = "chunk_size must be greater than 0";

fn model() -> Model {
    Voice::new("fails_on_high_ids", &["af_x"])
        .vocab(json!({"$": 0, "a": 2, "z": 10}))
        .load()
}

fn long_text() -> String {
    "a".repeat(600)
}

fn chunks(model: &Model, text: &str, size: usize, padding: usize) -> Vec<Vec<f32>> {
    model
        .stream_synthesis(text.to_string(), size, padding, CancellationToken::new())
        .unwrap()
        .map(|chunk| chunk.unwrap().into_vec())
        .collect()
}

fn lengths(chunks: &[Vec<f32>]) -> Vec<usize> {
    chunks.iter().map(Vec::len).collect()
}

fn cancelled() -> CancellationToken {
    let token = CancellationToken::new();
    token.cancel();
    token
}

fn stream_error(text: &str, size: usize, token: CancellationToken) -> DengjenError {
    model()
        .stream_synthesis(text.to_string(), size, 0, token)
        .err()
        .expect("the stream must be refused")
}

#[test]
fn rule079_streaming_is_supported() {
    assert!(model().supports_streaming_output());
}

#[test]
fn rule079_the_chunk_size_counts_256_samples_and_the_last_chunk_is_shorter() {
    assert_eq!(
        lengths(&chunks(&model(), &long_text(), 1, 0)),
        [256, 256, 92]
    );
    assert_eq!(lengths(&chunks(&model(), &long_text(), 2, 0)), [512, 92]);
}

#[test]
fn rule079_joined_chunks_equal_the_one_shot_audio_without_a_fade() {
    let model = Voice::new("echo", &["af_x"]).load();
    let whole = speak(&model, &long_text());
    assert_eq!(chunks(&model, &long_text(), 1, 0).concat(), whole);
}

#[test]
fn rule079_the_padding_has_no_effect() {
    let model = model();
    let unpadded = chunks(&model, &long_text(), 1, 0);
    for padding in [1, 100, usize::MAX] {
        assert_eq!(chunks(&model, &long_text(), 1, padding), unpadded);
    }
}

#[test]
fn rule079_a_huge_chunk_size_gives_one_chunk() {
    let model = model();
    let whole = speak(&model, &long_text());
    assert_eq!(chunks(&model, &long_text(), usize::MAX, 0), [whole]);
}

#[test]
fn rule079_a_chunk_size_of_zero_is_unsupported() {
    let error = stream_error("a", 0, CancellationToken::new());
    assert_eq!(error.category(), ErrorCategory::UnsupportedOperation);
    assert_eq!(error.message(), ZERO);
}

#[test]
fn rule079_a_chunk_size_of_zero_is_refused_even_when_cancelled() {
    assert_eq!(stream_error("a", 0, cancelled()).message(), ZERO);
}

#[test]
fn rule079_a_failing_network_fails_the_stream_call() {
    let error = stream_error("z", 1, CancellationToken::new());
    assert_eq!(error.category(), ErrorCategory::Inference, "{error}");
}

#[test]
fn rule079_an_already_cancelled_stream_is_empty_and_runs_no_inference() {
    let model = model();
    let mut stream = model
        .stream_synthesis("z".to_string(), 1, 0, cancelled())
        .unwrap();
    assert!(stream.next().is_none());
}

#[test]
fn rule079_cancelling_between_chunks_ends_the_stream_silently() {
    let (model, token) = (model(), CancellationToken::new());
    let mut stream = model
        .stream_synthesis(long_text(), 1, 0, token.clone())
        .unwrap();
    assert_eq!(stream.next().unwrap().unwrap().into_vec().len(), 256);
    token.cancel();
    assert!(stream.next().is_none());
    assert!(stream.next().is_none());
}
