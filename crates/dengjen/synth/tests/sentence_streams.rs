//! RULE-174 and the non-realtime half of RULE-219: lazy, parallel and batched streams.
mod common;

use common::*;
use dengjen_tts_core::CancellationToken;
use std::num::NonZeroUsize;

const POOL_PREFIX: &str = "dengjen_synth_";

fn bodies(count: usize) -> Vec<Vec<f32>> {
    (0..count).map(|i| vec![0.1 * (i + 1) as f32; 20]).collect()
}

fn fake(count: usize) -> Fake {
    let sentences = bodies(count).into_iter().map(Sentence::audio).collect();
    Fake::new(sentences).with_format(1000, 1)
}

fn expected(count: usize) -> Vec<Vec<f32>> {
    bodies(count).iter().map(|b| shaped(b, 1000, 1)).collect()
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

fn ok_items(items: &Items) -> Vec<Vec<f32>> {
    items
        .iter()
        .map(|i| i.as_ref().expect("ok item").clone())
        .collect()
}

fn rendezvous_for(fake: &mut Fake, sentences: &[usize]) {
    let group = Rendezvous::new(sentences.len());
    for sentence in sentences {
        fake.rendezvous
            .insert(*sentence, std::sync::Arc::clone(&group));
    }
}

#[test]
fn rule174_lazy_synthesizes_one_sentence_per_read() {
    let (s, state) = fake(3).synth();
    let mut stream = s
        .synthesize_lazy("hello world".to_string(), None)
        .expect("lazy");
    assert_eq!(
        state.calls(),
        vec![Call::Phonemize("hello world".to_string())]
    );
    assert_eq!(
        stream.next().expect("s0").expect("ok").into_vec(),
        expected(3)[0]
    );
    assert_eq!(state.speaks(), vec!["s0"]);
    assert!(stream.next().expect("s1").is_ok());
    assert_eq!(state.speaks(), vec!["s0", "s1"]);
    drop(stream);
    assert_eq!(state.speaks(), vec!["s0", "s1"]);
}

#[test]
fn rule174_lazy_runs_on_the_calling_thread_and_pooled_modes_on_the_pool() {
    let (s, state) = fake(4).synth();
    lazy(&s, None);
    let lazy_names = state.thread_names();
    assert!(lazy_names
        .iter()
        .all(|n| !n.as_deref().unwrap_or("").starts_with(POOL_PREFIX)));
    let (s, state) = fake(4).synth();
    parallel(&s, None);
    batched(&s, None, 2);
    let names = state.thread_names();
    assert_eq!(names.len(), 8);
    assert!(
        names
            .iter()
            .all(|n| n.as_deref().unwrap_or("").starts_with(POOL_PREFIX)),
        "{names:?}"
    );
}

#[test]
fn rule174_no_sentences_gives_an_empty_stream_in_every_mode() {
    let (s, _) = Fake::new(vec![]).synth();
    assert!(lazy(&s, None).is_empty());
    assert!(parallel(&s, None).is_empty());
    assert!(batched(&s, None, 3).is_empty());
    assert!(realtime(&s, None, 100).is_empty());
}

#[test]
fn rule174_a_phonemization_failure_fails_the_request_at_creation() {
    let mut failing = fake(2);
    failing.phonemize_error = Some("no phonemes".to_string());
    let (s, state) = failing.synth();
    let text = || "text".to_string();
    let size = NonZeroUsize::new(2).expect("non-zero");
    let errors = [
        expect_err(s.synthesize_lazy(text(), None)),
        expect_err(s.synthesize_parallel(text(), None)),
        expect_err(s.synthesize_batched(text(), None, size)),
        expect_err(s.synthesize_streamed(text(), None, 10, 0, CancellationToken::new())),
    ];
    for error in errors {
        assert!(matches!(error, DengjenError::PhonemizationError(ref m) if m == "no phonemes"));
    }
    assert!(state.speaks().is_empty());
}

#[test]
fn rule174_parallel_synthesizes_every_sentence_before_the_first_result() {
    let mut model = fake(4);
    rendezvous_for(&mut model, &[0, 1, 2, 3]);
    let (s, state) = model.synth();
    let mut stream = s
        .synthesize_parallel("t".to_string(), None)
        .expect("parallel");
    assert_eq!(sorted(state.speaks()), vec!["s0", "s1", "s2", "s3"]);
    let items: Items = stream.by_ref().map(|r| r.map(Audio::into_vec)).collect();
    assert_eq!(ok_items(&items), expected(4));
}

#[test]
fn rule174_batched_synthesizes_one_group_at_a_time_in_concurrent_groups() {
    let mut model = fake(5);
    rendezvous_for(&mut model, &[0, 1]);
    rendezvous_for(&mut model, &[2, 3]);
    let (s, state) = model.synth();
    let size = NonZeroUsize::new(2).expect("non-zero");
    let mut stream = s
        .synthesize_batched("t".to_string(), None, size)
        .expect("batched");
    assert!(
        state.speaks().is_empty(),
        "building the stream must not synthesize"
    );
    let mut seen = Vec::new();
    for (read, started) in [(0, 2), (1, 2), (2, 4), (3, 4), (4, 5)] {
        seen.push(stream.next().expect("item").expect("ok").into_vec());
        assert_eq!(state.speaks().len(), started, "after read {read}");
    }
    assert!(stream.next().is_none());
    assert_eq!(seen, expected(5));
    assert_eq!(sorted(state.speaks()), vec!["s0", "s1", "s2", "s3", "s4"]);
}

#[test]
fn rule174_batched_yields_the_same_audio_in_order_for_every_batch_size() {
    for size in [1, 2, 3, 5, 7] {
        let (s, _) = fake(5).synth();
        assert_eq!(
            ok_items(&batched(&s, None, size)),
            expected(5),
            "batch size {size}"
        );
    }
}

#[test]
fn rule174_every_mode_yields_one_shaped_result_per_sentence_in_order() {
    let (s, _) = fake(4).synth();
    assert_eq!(ok_items(&lazy(&s, None)), expected(4));
    assert_eq!(ok_items(&parallel(&s, None)), expected(4));
    assert_eq!(ok_items(&batched(&s, None, 3)), expected(4));
}

#[test]
fn rule174_modes_share_one_shaping_path_for_trimmed_tails_and_config() {
    let body = [loud(30), quiet(20)].concat();
    let sentences = vec![Sentence::audio(body.clone()), Sentence::audio(loud(25))];
    let (s, _) = Fake::new(sentences).with_format(1000, 1).synth();
    let config = cfg(None, Some(50), None, Some(7));
    let reference = lazy(&s, config.clone());
    assert_eq!(flat(&reference).len(), 30 + 7 + 25 + 7);
    assert_eq!(flat(&parallel(&s, config.clone())), flat(&reference));
    assert_eq!(flat(&batched(&s, config, 2)), flat(&reference));
}

#[test]
fn rule219_an_error_in_one_sentence_does_not_end_lazy_parallel_or_batched() {
    let sentences = vec![
        Sentence::audio(loud(20)),
        Sentence::failing("sentence two broke"),
        Sentence::audio(vec![0.3; 20]),
    ];
    let (s, _) = Fake::new(sentences).with_format(1000, 1).synth();
    for items in [
        lazy(&s, None),
        parallel(&s, None),
        batched(&s, None, 2),
        batched(&s, None, 1),
    ] {
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[0].as_ref().expect("first"),
            &shaped(&loud(20), 1000, 1)
        );
        assert!(
            matches!(&items[1], Err(DengjenError::InferenceError(m)) if m == "sentence two broke")
        );
        assert_eq!(
            items[2].as_ref().expect("third"),
            &shaped(&[0.3; 20], 1000, 1)
        );
    }
}

#[test]
fn rule219_a_failing_first_sentence_does_not_stop_later_sentences_being_synthesized() {
    let sentences = vec![Sentence::failing("first broke"), Sentence::audio(loud(20))];
    let (s, state) = Fake::new(sentences).with_format(1000, 1).synth();
    let items = lazy(&s, None);
    assert!(items[0].is_err());
    assert_eq!(
        items[1].as_ref().expect("second"),
        &shaped(&loud(20), 1000, 1)
    );
    assert_eq!(state.speaks(), vec!["s0", "s1"]);
}

#[test]
fn a_phoneme_string_is_spoken_as_one_sentence_without_phonemizing() {
    let (s, state) = fake(2).synth();
    let items: Vec<_> = s
        .synthesize_phonemes("s1".to_string(), None)
        .expect("stream")
        .map(|audio| audio.expect("audio").into_vec())
        .collect();
    assert_eq!(items, vec![expected(2)[1].clone()]);
    assert_eq!(state.calls(), vec![Call::Speak("s1".to_string())]);
}

#[test]
fn a_phoneme_string_streams_in_realtime_without_phonemizing() {
    let (s, state) = fake(1).synth();
    let samples: Vec<_> = s
        .synthesize_phonemes_streamed("s0".to_string(), None, 55, 3, CancellationToken::new())
        .expect("stream")
        .collect();
    assert!(!samples.is_empty());
    assert!(samples.iter().all(Result::is_ok));
    assert_eq!(state.streams(), vec![("s0".to_string(), 55, 3)]);
    assert!(!state
        .calls()
        .iter()
        .any(|call| matches!(call, Call::Phonemize(_))));
}

#[test]
fn rule219_a_shaping_error_in_one_sentence_does_not_end_the_other_modes() {
    let sentences = vec![Sentence::audio(vec![0.25]), Sentence::audio(loud(20))];
    let (s, _) = Fake::new(sentences).with_format(22050, 1).synth();
    let config = cfg(Some(100), None, None, None);
    for items in [
        lazy(&s, config.clone()),
        parallel(&s, config.clone()),
        batched(&s, config, 1),
    ] {
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[0], Err(DengjenError::OperationError(_))));
        assert!(items[1].is_ok());
    }
}
