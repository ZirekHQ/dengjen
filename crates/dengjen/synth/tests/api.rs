//! Public surface: batch size, thread pool, model delegation, auto-trait bounds.
mod common;

use common::*;
use std::sync::Arc;

#[test]
fn default_batch_size_is_the_core_count_capped_at_four() {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    assert_eq!(dengjen_tts::default_batch_size().get(), cores.clamp(1, 4));
}

#[test]
fn the_synthesis_pool_is_built_once_and_sized_at_four_threads_per_core() {
    let first = dengjen_tts::synthesis_thread_pool().expect("pool");
    let second = dengjen_tts::synthesis_thread_pool().expect("pool");
    assert!(std::ptr::eq(first, second));
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    assert_eq!(first.current_num_threads(), cores * 4);
    let mut names = first.broadcast(|_| std::thread::current().name().map(str::to_owned));
    names.sort();
    assert!(names.iter().all(|n| n
        .as_deref()
        .is_some_and(|n| n.starts_with("dengjen_synth_"))));
    assert_eq!(names.len(), cores * 4);
}

#[test]
fn max_appended_silence_is_sixty_seconds() {
    assert_eq!(dengjen_tts::MAX_APPENDED_SILENCE_MS, 60_000);
}

#[test]
fn text_reaches_the_model_verbatim() {
    let (s, state) = Fake::new(vec![Sentence::audio(loud(20))])
        .with_format(1000, 1)
        .synth();
    let text = "  Hello, wörld!\n\t ".to_string();
    s.synthesize_lazy(text.clone(), None).expect("lazy").count();
    assert_eq!(state.calls()[0], Call::Phonemize(text));
}

#[test]
fn the_synthesizer_delegates_every_model_method() {
    let mut fake =
        Fake::new(vec![Sentence::audio(loud(20)), Sentence::audio(loud(20))]).with_format(1000, 1);
    fake.speakers.insert(3, "ann".to_string());
    fake.interrupt_result = true;
    let (s, state) = fake.synth();
    assert_eq!(s.audio_output_info().expect("info").sample_rate, 1000);
    assert_eq!(s.phonemize_text("x").expect("p").to_vec(), vec!["s0", "s1"]);
    assert_eq!(
        s.speak_one_sentence("s0".to_string())
            .expect("a")
            .samples
            .len(),
        20
    );
    assert_eq!(
        s.speak_batch(vec!["s0".into(), "s1".into()])
            .expect("b")
            .len(),
        2
    );
    assert!(s.get_default_synthesis_config().expect("d").is_some());
    assert!(s.get_fallback_synthesis_config().expect("f").is_none());
    s.set_fallback_synthesis_config(&SynthesisConfig::default())
        .expect("set");
    assert_eq!(s.get_language().expect("l").as_deref(), Some("xx-FAKE"));
    assert_eq!(s.get_speakers().expect("sp").map(|m| m.len()), Some(1));
    assert!(s.supports_streaming_output());
    assert!(s.interrupt());
    assert_eq!(
        s.properties().map(|p| p.len()).ok(),
        s.clone_model().properties().map(|p| p.len()).ok()
    );
    let stream = s
        .stream_synthesis("s0".to_string(), 7, 2, CancellationToken::new())
        .expect("stream");
    assert!(stream.count() >= 1);
    let calls = state.calls();
    assert!(calls.contains(&Call::SetFallback));
    assert!(calls.contains(&Call::Interrupt));
    assert!(calls.contains(&Call::Batch(vec!["s0".into(), "s1".into()])));
    assert_eq!(state.streams(), vec![("s0".to_string(), 7, 2)]);
}

#[test]
fn clone_model_returns_the_same_backend() {
    let (model, _) = Fake::new(vec![]).model();
    let s = DengjenSpeechSynthesizer::new(Arc::clone(&model)).expect("new");
    assert!(std::ptr::addr_eq(
        Arc::as_ptr(&s.clone_model()),
        Arc::as_ptr(&model)
    ));
}

#[test]
fn creation_does_not_query_the_audio_info() {
    let mut fake = Fake::new(vec![]);
    fake.info_error = Some("no info".to_string());
    let (model, _) = fake.model();
    let s = DengjenSpeechSynthesizer::new(model).expect("creation succeeds");
    assert!(
        matches!(s.audio_output_info(), Err(DengjenError::OperationError(m)) if m == "no info")
    );
}

#[test]
fn stream_types_have_the_documented_auto_traits() {
    use std::panic::{RefUnwindSafe, UnwindSafe};
    fn send<T: Send>() {}
    fn unwind<T: UnwindSafe + RefUnwindSafe>() {}
    send::<dengjen_tts::DengjenSpeechStreamLazy>();
    send::<dengjen_tts::DengjenSpeechStreamParallel>();
    send::<dengjen_tts::DengjenSpeechStreamBatched>();
    send::<dengjen_tts::RealtimeSpeechStream>();
    send::<dengjen_tts::AudioChunkStream>();
    unwind::<dengjen_tts::DengjenSpeechStreamParallel>();
    unwind::<dengjen_tts::DengjenSpeechStreamBatched>();
    unwind::<dengjen_tts::RealtimeSpeechStream>();
}

#[test]
fn audio_output_config_is_clone() {
    let config = AudioOutputConfig {
        rate: Some(1),
        volume: Some(2),
        pitch: Some(3),
        appended_silence_ms: Some(4),
    };
    let copy = config.clone();
    assert_eq!(copy.appended_silence_ms, Some(4));
    assert_eq!(
        (config.rate, config.volume, config.pitch),
        (copy.rate, copy.volume, copy.pitch)
    );
}

#[test]
fn synthesize_samples_routes_every_mode_and_collects_all_audio() {
    use dengjen_tts::StreamMode;
    let sentences = vec![Sentence::audio(loud(20)), Sentence::audio(loud(30))];
    let (s, _) = Fake::new(sentences).with_format(1000, 1).synth();
    let modes = [
        StreamMode::Lazy,
        StreamMode::Parallel,
        StreamMode::Batched {
            batch_size: std::num::NonZeroUsize::new(2).expect("nz"),
        },
    ];
    for mode in modes {
        let stream = s
            .synthesize_samples("t".to_string(), None, mode)
            .expect("stream");
        let total: usize = stream.map(|r| r.expect("ok").len()).sum();
        assert_eq!(total, 50);
    }
    let mode = StreamMode::Realtime {
        chunk_size: 10,
        chunk_padding: 0,
        cancel_token: CancellationToken::new(),
    };
    let stream = s
        .synthesize_samples("t".to_string(), None, mode)
        .expect("stream");
    assert!(stream.map(|r| r.expect("ok").len()).sum::<usize>() >= 40);
}

#[test]
fn rule219_synthesize_samples_passes_on_a_sentence_error() {
    use dengjen_tts::StreamMode;
    let sentences = vec![Sentence::audio(loud(20)), Sentence::failing("bad")];
    let (s, _) = Fake::new(sentences).with_format(1000, 1).synth();
    let items: Vec<_> = s
        .synthesize_samples("t".to_string(), None, StreamMode::Lazy)
        .expect("stream")
        .collect();
    assert_eq!(items.len(), 2);
    assert!(matches!(&items[0], Ok(samples) if samples.len() == 20));
    assert!(matches!(&items[1], Err(DengjenError::InferenceError(m)) if m == "bad"));
}
