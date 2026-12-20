//! Every request opens a `synthesis_request` span with a `chunk` child per result.
mod common;

use common::*;
use tracing_test::traced_test;

fn fake() -> DengjenSpeechSynthesizer {
    let sentences = vec![Sentence::audio(loud(20)), Sentence::audio(loud(30))];
    Fake::new(sentences).with_format(1000, 1).synth().0
}

#[traced_test]
#[test]
fn lazy_requests_log_chunk_ready_inside_their_spans() {
    lazy(&fake(), None);
    assert!(logs_contain(
        "synthesis_request{mode=\"lazy\"}:chunk{chunk_index=0}"
    ));
    assert!(logs_contain(
        "synthesis_request{mode=\"lazy\"}:chunk{chunk_index=1}"
    ));
    assert!(logs_contain("chunk_ready"));
    assert!(logs_contain("sample_count=20"));
}

#[traced_test]
#[test]
fn parallel_requests_log_chunk_ready_inside_their_spans() {
    parallel(&fake(), None);
    assert!(logs_contain(
        "synthesis_request{mode=\"parallel\"}:chunk{chunk_index=1}"
    ));
    assert!(logs_contain("chunk_ready"));
}

#[traced_test]
#[test]
fn batched_requests_log_chunk_ready_inside_their_spans() {
    batched(&fake(), None, 2);
    assert!(logs_contain(
        "synthesis_request{mode=\"batched\"}:chunk{chunk_index=0}"
    ));
    assert!(logs_contain("chunk_ready"));
}

#[traced_test]
#[test]
fn realtime_requests_log_chunk_ready_inside_their_spans() {
    realtime(&fake(), None, 10);
    assert!(logs_contain(
        "synthesis_request{mode=\"realtime\"}:chunk{chunk_index=0}"
    ));
    assert!(logs_contain("chunk_ready"));
}

#[traced_test]
#[test]
fn a_failed_sentence_logs_no_ready_event() {
    let (s, _) = Fake::new(vec![Sentence::failing("bad")])
        .with_format(1000, 1)
        .synth();
    lazy(&s, None);
    assert!(logs_contain("synthesis_request{mode=\"lazy\"}"));
    assert!(!logs_contain("chunk_ready"));
}

#[traced_test]
#[test]
fn model_events_are_nested_under_the_request_span() {
    lazy(&fake(), None);
    assert!(logs_contain(
        "synthesis_request{mode=\"lazy\"}: tracing::common: fake_phonemize"
    ));
    assert!(logs_contain(
        "chunk{chunk_index=0}: tracing::common: fake_speak"
    ));
}
