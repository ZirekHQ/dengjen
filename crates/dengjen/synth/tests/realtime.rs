//! RULE-037, 173, 175, 218 and the start-error half of RULE-219 for the realtime stream.
//!
//! These tests compare prefixes and Ok/Err structure. The faded tail of a sentence (RULE-036) and
//! the end of the stream at its first error (RULE-219) are covered in `approved_changes.rs`.
mod common;

use common::*;

const NO_AUDIO: &str =
    "Sonic Error: failed to apply audio config. Invalid parameter value for rate, volume, or pitch";

/// One step of Sonic's 16-bit samples, which a different input split can add or remove.
const SONIC_STEP: f32 = 1.001 / 32767.0;

fn fake(sentences: Vec<Sentence>) -> Fake {
    Fake::new(sentences).with_format(1000, 1)
}

fn four_chunks() -> Sentence {
    Sentence::chunks_of(loud(80), 20)
}

fn start(
    s: &DengjenSpeechSynthesizer,
    token: &CancellationToken,
    config: Option<AudioOutputConfig>,
) -> dengjen_tts::RealtimeSpeechStream {
    s.synthesize_streamed("text".to_string(), config, 10, 3, token.clone())
        .expect("realtime")
}

fn assert_prefix_is_loud(ok: &[f32], faded_tail: usize, whole: usize) {
    assert!(ok.len() <= whole, "{} samples delivered", ok.len());
    assert!(
        ok.len() >= whole - faded_tail - 15,
        "{} samples delivered",
        ok.len()
    );
    assert!(ok.iter().take(whole - faded_tail).all(|s| *s == 0.5));
}

#[test]
fn rule037_chunk_size_grows_by_the_base_for_four_sentences_then_plateaus() {
    let (s, state) = fake((0..7).map(|_| Sentence::audio(loud(20))).collect()).synth();
    let stream = s.synthesize_streamed("t".to_string(), None, 100, 3, CancellationToken::new());
    assert!(stream.expect("realtime").all(|item| item.is_ok()));
    assert_eq!(state.chunk_sizes(), vec![100, 200, 300, 400, 500, 500, 500]);
    assert!(state.streams().iter().all(|(_, _, padding)| *padding == 3));
}

#[test]
fn rule037_sentences_0_1_4_and_9_get_100_200_500_and_500() {
    let (s, state) = fake((0..10).map(|_| Sentence::audio(loud(20))).collect()).synth();
    realtime(&s, None, 100);
    let sizes = state.chunk_sizes();
    assert_eq!(
        [sizes[0], sizes[1], sizes[4], sizes[9]],
        [100, 200, 500, 500]
    );
}

#[test]
fn rule037_the_size_is_capped_at_1_000_000_and_never_overflows() {
    let cases: [(usize, Vec<usize>); 4] = [
        (
            400_000,
            vec![400_000, 800_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000],
        ),
        (
            250_000,
            vec![250_000, 500_000, 750_000, 1_000_000, 1_000_000],
        ),
        (usize::MAX, vec![1_000_000; 3]),
        (0, vec![0; 3]),
    ];
    for (base, expected) in cases {
        let (s, state) = fake(expected.iter().map(|_| Sentence::audio(loud(20))).collect()).synth();
        realtime(&s, None, base);
        assert_eq!(state.chunk_sizes(), expected, "base {base}");
    }
}

#[test]
fn rule175_the_model_receives_the_request_token() {
    let (s, state) = fake(vec![Sentence::audio(loud(20))]).synth();
    let token = CancellationToken::new();
    start(&s, &token, None).count();
    let seen = state.tokens();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].points_to_same_flag(&token));
}

#[test]
fn rule175_cancelling_before_the_start_ends_the_stream_silently_and_starts_no_sentence() {
    let (s, state) = fake(vec![four_chunks(), four_chunks()]).synth();
    let token = CancellationToken::new();
    token.cancel();
    let mut stream = start(&s, &token, cfg(None, None, None, Some(1000)));
    assert!(stream.next().is_none());
    assert!(stream.next().is_none());
    drop((stream, s));
    assert!(state.model_dropped.wait(), "the producer never finished");
    assert!(state.streams().is_empty());
}

#[test]
fn rule175_cancelling_discards_queued_chunks_and_starts_no_further_sentence() {
    let mut model = fake(vec![four_chunks(), four_chunks()]);
    let (reached, hold) = (Gate::new(), Gate::new());
    model.reached.insert((0, 3), reached.clone());
    model.hold.insert((0, 3), hold.clone());
    let (s, state) = model.synth();
    let token = CancellationToken::new();
    let mut stream = start(&s, &token, cfg(None, None, None, Some(1000)));
    assert!(reached.wait(), "three chunks should be queued by now");
    token.cancel();
    hold.open();
    assert!(stream.next().is_none());
    assert!(stream.next().is_none());
    drop((stream, s));
    assert!(state.model_dropped.wait(), "the producer never finished");
    assert_eq!(state.streams().len(), 1);
    assert!(!state.produced().contains(&(1, 0)));
}

#[test]
fn rule175_cancelling_after_the_first_chunk_ends_the_stream_without_an_error() {
    let (s, _) = fake(vec![four_chunks()]).synth();
    let token = CancellationToken::new();
    let mut stream = start(&s, &token, None);
    assert!(matches!(stream.next(), Some(Ok(samples)) if !samples.is_empty()));
    token.cancel();
    assert!(stream.next().is_none());
    assert_eq!(stream.count(), 0);
}

#[test]
fn rule175_cancelling_while_the_reader_waits_ends_the_stream_without_the_late_item() {
    let crashing = vec![Chunk::Panic(Panic::Str("late failure"))];
    let mut model = fake(vec![Sentence::audio(loud(20)).with_chunks(crashing)]);
    let (reached, hold) = (Gate::new(), Gate::new());
    model.reached.insert((0, 0), reached.clone());
    model.hold.insert((0, 0), hold.clone());
    let (s, _) = model.synth();
    let token = CancellationToken::new();
    let mut stream = start(&s, &token, None);
    assert!(reached.wait(), "the producer never reached chunk 0");
    let (entering, entered) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        entering.send(()).unwrap();
        stream.next().is_none()
    });
    entered.recv().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    token.cancel();
    hold.open();
    assert!(
        reader.join().unwrap(),
        "an item arrived after the cancellation"
    );
}

#[test]
fn rule175_a_realtime_stream_delivers_the_first_chunk_before_the_model_makes_the_second() {
    let mut model = fake(vec![Sentence::parts(vec![loud(500), loud(500)])]);
    let hold = Gate::new();
    model.hold.insert((0, 1), hold.clone());
    let (s, state) = model.synth();
    let first_stream = start(&s, &CancellationToken::new(), None);
    let reader = pump(first_stream);
    let first = reader.next().expect("an item").expect("an ok item");
    assert!(
        first.len() >= 495,
        "only {} samples before chunk 2",
        first.len()
    );
    assert!(first.iter().take(495).all(|s| *s == 0.5));
    assert!(
        !state.produced().contains(&(0, 1)),
        "chunk 2 was produced before chunk 1 arrived"
    );
    hold.open();
    let mut total = first.len();
    while let Some(item) = reader.next() {
        total += item.expect("ok").len();
    }
    assert_eq!(total, 1000);
}

#[test]
fn rule175_dropping_the_stream_stops_the_producer_at_its_next_send() {
    let mut model = fake(vec![four_chunks(), four_chunks()]);
    let hold = Gate::new();
    model.hold.insert((0, 2), hold.clone());
    let (s, state) = model.synth();
    let mut stream = start(&s, &CancellationToken::new(), None);
    assert!(matches!(stream.next(), Some(Ok(samples)) if !samples.is_empty()));
    drop((stream, s));
    hold.open();
    assert!(state.model_dropped.wait(), "the producer never finished");
    assert!(!state.produced().contains(&(0, 3)));
    assert_eq!(state.streams().len(), 1);
}

#[test]
fn rule175_dropping_the_stream_stops_the_producer_while_every_chunk_is_quiet() {
    let mut model = fake(vec![Sentence::chunks_of(quiet(400), 20), four_chunks()]);
    let (reached, hold) = (Gate::new(), Gate::new());
    model.reached.insert((0, 1), reached.clone());
    model.hold.insert((0, 1), hold.clone());
    let (s, state) = model.synth();
    let stream = start(&s, &CancellationToken::new(), None);
    assert!(reached.wait(), "the producer never reached chunk 1");
    drop((stream, s));
    hold.open();
    assert!(state.model_dropped.wait(), "the producer never finished");
    assert!(!state.produced().contains(&(0, 2)));
    assert_eq!(state.streams().len(), 1);
}

#[test]
fn rule173_a_long_quiet_start_is_streamed_unchanged() {
    let body = [quiet(1_000_000), loud(1000)].concat();
    let (s, _) = fake(vec![Sentence::chunks_of(body, 1000)]).synth();
    let out = flat(&realtime(&s, None, 1000));
    assert_eq!(out.len(), 1_001_000);
    assert!(out[..1_000_000].iter().all(|s| *s == 0.001));
    assert!(out[1_000_000..1_000_995].iter().all(|s| *s == 0.5));
}

#[test]
fn rule218_a_worker_panic_surfaces_as_a_final_inference_error_for_every_payload_type() {
    let payloads = [
        (Panic::Str("boom str"), "boom str"),
        (Panic::Text("boom string".to_string()), "boom string"),
        (Panic::Other, "non-string panic payload"),
    ];
    for (payload, text) in payloads {
        let chunks = vec![Chunk::Audio(loud(5)), Chunk::Panic(payload)];
        let second = Sentence::audio(loud(20)).with_chunks(chunks);
        let (s, _) = fake(vec![Sentence::chunks_of(loud(20), 10), second]).synth();
        let items = realtime(&s, None, 10);
        let expected = format!("synthesis worker panicked: {text}");
        assert!(
            matches!(items.last(), Some(Err(DengjenError::InferenceError(m))) if *m == expected)
        );
        assert_eq!(err_count(&items), 1);
        assert_close(&before_first_err(&items), &shaped(&loud(20), 1000, 1), 1e-6);
    }
}

#[test]
fn rule218_a_panic_while_starting_a_sentence_is_reported_the_same_way() {
    let second = Sentence::audio(loud(20)).with_start_panic(Panic::Str("start boom"));
    let (s, _) = fake(vec![
        Sentence::audio(loud(20)),
        second,
        Sentence::audio(loud(20)),
    ])
    .synth();
    let items = realtime(&s, None, 10);
    let expected = "synthesis worker panicked: start boom";
    assert!(matches!(items.last(), Some(Err(DengjenError::InferenceError(m))) if m == expected));
    assert_eq!(err_count(&items), 1);
    assert_prefix_is_loud(&before_first_err(&items), 5, 20);
}

#[test]
fn rule218_the_pool_and_later_requests_keep_working_after_a_worker_panic() {
    let crashing = Sentence::audio(loud(20)).with_start_panic(Panic::Str("first request dies"));
    let (s, _) = fake(vec![crashing]).synth();
    assert_eq!(err_count(&realtime(&s, None, 10)), 1);
    let (healthy, _) = fake(vec![Sentence::audio(loud(40)), Sentence::audio(loud(40))]).synth();
    assert_eq!(flat(&realtime(&healthy, None, 10)).len(), 80);
    assert_eq!(flat(&parallel(&healthy, None)).len(), 80);
    assert_eq!(flat(&batched(&healthy, None, 2)).len(), 80);
}

#[test]
fn rule219_a_sentence_that_cannot_start_delivers_one_error_and_ends_the_stream() {
    let broken = Sentence::audio(loud(20)).with_start_error("cannot start");
    let sentences = vec![
        Sentence::chunks_of(loud(20), 10),
        broken,
        Sentence::audio(loud(20)),
    ];
    let (s, state) = fake(sentences).synth();
    let items = realtime(&s, None, 10);
    assert!(
        matches!(items.last(), Some(Err(DengjenError::InferenceError(m))) if m == "cannot start")
    );
    assert_eq!(err_count(&items), 1);
    assert_prefix_is_loud(&before_first_err(&items), 5, 20);
    drop(s);
    assert!(state.model_dropped.wait(), "the producer never finished");
    assert_eq!(
        state.streams().len(),
        2,
        "sentence three must not be started"
    );
}

#[test]
fn rule219_a_model_without_streaming_output_yields_exactly_one_unsupported_error() {
    let mut model = fake(vec![Sentence::audio(loud(20)), Sentence::audio(loud(20))]);
    model.streaming = false;
    let (s, state) = model.synth();
    let items = realtime(&s, None, 10);
    let text = "Streaming synthesis is not supported for this model";
    assert_eq!(items.len(), 1);
    assert!(matches!(&items[0], Err(DengjenError::UnsupportedOperation(m)) if m == text));
    drop(s);
    assert!(state.model_dropped.wait());
    assert_eq!(state.streams().len(), 1);
}

#[test]
fn rule219_a_chunk_error_is_reported_as_an_error_item_with_the_models_text() {
    let chunks = vec![
        Chunk::Audio(loud(20)),
        Chunk::Fail("decode failed".to_string()),
        Chunk::Audio(loud(20)),
    ];
    let (s, _) = fake(vec![Sentence::audio(loud(20)).with_chunks(chunks)]).synth();
    let items = realtime(&s, None, 10);
    let error = first_err(&items).expect("an error item");
    assert!(matches!(error, DengjenError::InferenceError(m) if m == "decode failed"));
    assert_eq!(before_first_err(&items), loud(15));
}

#[test]
fn rule219_an_audio_info_failure_fails_synthesize_streamed_at_creation_only() {
    let mut model = fake(vec![Sentence::audio(loud(20))]);
    model.info_error = Some("no audio info".to_string());
    let (s, _) = model.synth();
    let error =
        expect_err(s.synthesize_streamed("t".to_string(), None, 10, 0, CancellationToken::new()));
    assert!(matches!(error, DengjenError::OperationError(ref m) if m == "no audio info"));
    assert_eq!(flat(&lazy(&s, None)).len(), 20);
}

#[test]
fn rule217_volume_zero_mutes_a_realtime_stream_without_changing_its_length() {
    let (s, _) = Fake::new(vec![Sentence::chunks_of(loud(1000), 300)])
        .with_format(16000, 1)
        .synth();
    let out = flat(&realtime(&s, cfg(None, Some(0), None, None), 300));
    assert_eq!(out.len(), 1000);
    assert!(out.iter().all(|s| *s == 0.0));
}

#[test]
fn rule217_a_realtime_sentence_the_processor_turns_into_nothing_is_the_no_audio_error() {
    let (s, _) = Fake::new(vec![Sentence::audio(vec![0.25])])
        .with_format(22050, 1)
        .synth();
    let items = realtime(&s, cfg(Some(100), None, None, None), 10);
    assert!(matches!(first_err(&items), Some(DengjenError::OperationError(m)) if m == NO_AUDIO));
    assert!(before_first_err(&items).is_empty());
}

#[test]
fn rule217_a_realtime_sentence_without_audio_is_not_an_error_when_settings_are_on() {
    let sentences = vec![Sentence::parts(vec![vec![]]), Sentence::audio(loud(100))];
    let (s, _) = fake(sentences).synth();
    let items = realtime(&s, cfg(Some(100), None, None, None), 10);
    assert_eq!(err_count(&items), 0);
    assert!(!flat(&items).is_empty());
}

#[test]
fn rule173_realtime_settings_follow_the_processor_across_chunk_seams() {
    let input = sine(16000, 16000);
    let (s, _) = Fake::new(vec![Sentence::chunks_of(input.clone(), 2000)])
        .with_format(16000, 1)
        .synth();
    let out = flat(&realtime(&s, cfg(Some(40), Some(80), None, None), 2000));
    let oracle = sonic(&input, 16000, 1, 2.5, 0.8, 1.0);
    let half = oracle.len() / 2;
    assert!(out.len() >= half);
    assert_close(&out[..half], &oracle[..half], SONIC_STEP);
}

#[test]
fn rule035_realtime_silence_follows_each_sentence() {
    let sentences = vec![
        Sentence::chunks_of(loud(1000), 400),
        Sentence::chunks_of(loud(1000), 400),
    ];
    let (s, _) = Fake::new(sentences).with_format(16000, 1).synth();
    let out = flat(&realtime(&s, cfg(None, None, None, Some(1000)), 400));
    assert_eq!(out.len(), 2 * (1000 + 16_000));
    assert!(out[1000..17_000].iter().all(|s| *s == 0.0));
    assert!((out[17_000] - 0.5).abs() < 1e-3);
    assert!(out[18_000..].iter().all(|s| *s == 0.0));
}

#[test]
fn rule035_zero_realtime_silence_adds_no_empty_item() {
    let (s, _) = Fake::new(vec![Sentence::chunks_of(loud(1000), 400)])
        .with_format(16000, 1)
        .synth();
    let items = realtime(&s, cfg(None, None, None, Some(0)), 400);
    assert_eq!(err_count(&items), 0);
    assert!(items.iter().flatten().all(|chunk| !chunk.is_empty()));
    assert_eq!(flat(&items).len(), 1000);
}

#[test]
fn realtime_without_a_config_delivers_the_models_audio_up_to_the_last_5_ms() {
    let sentences = vec![
        Sentence::chunks_of(loud(100), 30),
        Sentence::chunks_of(vec![0.3; 100], 30),
    ];
    let (s, _) = fake(sentences).synth();
    let out = flat(&realtime(&s, None, 30));
    assert!(out.len() <= 200 && out.len() >= 190);
    assert!(out.iter().take(95).all(|s| *s == 0.5));
}
