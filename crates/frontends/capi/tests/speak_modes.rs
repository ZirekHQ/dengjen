//! Speak modes, event sequences, stop/cancel, error mapping, speak-to-file.
mod support;
use std::ffi::CString;
use support::*;

const SPEECH: i32 = synth_event::SYNTH_EVENT_SPEECH;
const FINISHED: i32 = synth_event::SYNTH_EVENT_FINISHED;
const ERROR: i32 = synth_event::SYNTH_EVENT_ERROR;

#[test]
fn rule125_constants_have_the_documented_values() {
    assert_eq!(
        (
            synth_mode::SYNTH_MODE_LAZY,
            synth_mode::SYNTH_MODE_PARALLEL,
            synth_mode::SYNTH_MODE_REALTIME,
            synth_mode::SYNTH_MODE_BATCHED
        ),
        (0, 1, 2, 3)
    );
    assert_eq!((SPEECH, FINISHED, ERROR), (0, 1, 2));
    assert_eq!(
        (
            error_codes::INVALID_SYNTHESIS_MODE,
            error_codes::FAILED_TO_LOAD_RESOURCE,
            error_codes::PHONEMIZATION_ERROR,
            error_codes::OPERATION_ERROR,
            error_codes::INVALID_UTF8_SEQUENCE,
            error_codes::UNKNOWN_ERROR,
            error_codes::NULL_POINTER,
            error_codes::INFERENCE_ERROR,
            error_codes::INVALID_CONFIGURATION,
            error_codes::UNSUPPORTED_OPERATION
        ),
        (16, 17, 18, 19, 20, 21, 22, 23, 24, 25)
    );
}

#[test]
fn rule127_128_183_blocking_lazy_parallel_batched_send_speech_then_finished() {
    for mode in [
        synth_mode::SYNTH_MODE_LAZY,
        synth_mode::SYNTH_MODE_PARALLEL,
        synth_mode::SYNTH_MODE_BATCHED,
    ] {
        let voice = voice_with(Script::Speak);
        let log = EventLog::leak();
        assert_eq!(
            speak(voice, &params(mode, 0, log)),
            (0, String::new()),
            "mode {mode}"
        );
        assert_eq!(log.types(), vec![SPEECH, FINISHED], "mode {mode}");
        let speech = log.speech();
        assert_pcm(&speech[0], 53);
        let entries = log.entries.lock().unwrap();
        assert_eq!((entries[1].1, entries[1].2.len()), (0, 0));
        drop(entries);
        unload(voice);
    }
}

#[test]
fn rule128_nonblocking_returns_before_events_and_delivers_them_on_another_thread() {
    for mode in [synth_mode::SYNTH_MODE_LAZY, synth_mode::SYNTH_MODE_BATCHED] {
        let voice = voice_with(Script::Speak);
        let log = EventLog::leak();
        assert_eq!(speak(voice, &params(mode, 1, log)).0, 0);
        assert!(log.wait_for(FINISHED, 1));
        assert_eq!(log.types(), vec![SPEECH, FINISHED]);
        unload(voice);
    }
}

#[test]
fn rule039_125_realtime_streams_every_chunk_then_finished() {
    let voice = voice_with(Script::Stream {
        chunks: 3,
        sleep_ms: 1,
    });
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 0, log)).0,
        0
    );
    assert_eq!(log.types(), vec![SPEECH, FINISHED]);
    for chunk in log.speech() {
        assert_eq!(chunk.len() % 2, 0);
    }
    unload(voice);
}

#[test]
fn rule183_callback_returning_non_zero_stops_without_finished() {
    let voice = voice_with(Script::Stream {
        chunks: 5,
        sleep_ms: 1,
    });
    let log = EventLog::leak();
    log.stop_after.store(2, Ordering::SeqCst);
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 0, log)).0,
        0
    );
    assert_eq!(log.types(), vec![SPEECH, SPEECH]);
    unload(voice);

    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    log.stop_after.store(1, Ordering::SeqCst);
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 0, log)).0,
        0
    );
    assert_eq!(log.types(), vec![SPEECH]);
    unload(voice);
}

#[test]
fn rule182_222_stream_error_is_one_error_event_without_finished_and_out_error_succeeds() {
    // kind -> expected code: resource 17, phonemization 18, inference 23, configuration 24,
    // unsupported 25, operation 19.
    for (kind, code) in [(0, 17), (1, 18), (2, 23), (3, 24), (4, 25), (5, 19)] {
        let voice = voice_with(Script::FailSpeak(kind));
        let log = EventLog::leak();
        assert_eq!(
            speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 0, log)),
            (0, String::new())
        );
        assert_eq!(log.types(), vec![ERROR], "kind {kind}");
        assert_eq!(log.error_codes(), vec![code], "kind {kind}");
        unload(voice);
    }
}

#[test]
fn rule222_failure_before_streaming_is_reported_in_out_error_when_blocking() {
    for (kind, code) in [(0, 17), (1, 18), (2, 23), (3, 24), (4, 25), (5, 19)] {
        let voice = voice_with(Script::FailPhonemize(kind));
        let log = EventLog::leak();
        let (got, message) = speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 0, log));
        assert_eq!(got, code, "kind {kind}");
        assert!(
            message.contains(&format!("scripted failure {kind}")),
            "{message}"
        );
        assert!(log.types().is_empty());
        unload(voice);
    }
}

#[test]
fn rule127_nonblocking_failure_arrives_as_an_event_not_in_out_error() {
    let voice = voice_with(Script::FailPhonemize(1));
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)),
        (0, String::new())
    );
    assert!(log.wait_for(ERROR, 1));
    assert_eq!(log.types(), vec![ERROR]);
    assert_eq!(log.error_codes(), vec![18]);
    unload(voice);
}

#[test]
fn rule127_nonblocking_worker_panic_is_an_error_event_with_code_23() {
    let voice = voice_with(Script::Panic);
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)).0,
        0
    );
    assert!(log.wait_for(ERROR, 1));
    assert_eq!(log.error_codes(), vec![23]);
    assert_eq!(log.count(FINISHED), 0);
    unload(voice);
}

#[test]
fn rule127_blocking_panic_is_caught_at_the_boundary_as_the_panic_code() {
    let voice = voice_with(Script::Panic);
    let log = EventLog::leak();
    let (code, _) = speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 0, log));
    assert_ne!(code, 0);
    assert!(log.count(FINISHED) == 0);
    unload(voice);
}

#[test]
fn rule125_unknown_mode_is_16_without_events_when_blocking() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    for mode in [4, 99, -1, i32::MAX] {
        assert_eq!(
            speak(voice, &params(mode, 0, log)),
            (16, "synthesis mode is not a recognized value".to_string()),
            "mode {mode}"
        );
    }
    assert!(log.types().is_empty());
    unload(voice);
}

#[test]
fn rule125_127_unknown_mode_when_nonblocking_is_one_error_event_16() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    assert_eq!(speak(voice, &params(99, 1, log)), (0, String::new()));
    assert!(log.wait_for(ERROR, 1));
    assert_eq!(log.types(), vec![ERROR]);
    assert_eq!(log.error_codes(), vec![16]);
    unload(voice);
}

#[test]
fn rule181_183_cancel_stops_a_realtime_stream_and_finished_is_still_sent() {
    let voice = voice_with(Script::Stream {
        chunks: 2000,
        sleep_ms: 5,
    });
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 1, log)).0,
        0
    );
    assert!(log.wait_for(SPEECH, 1));
    assert_eq!(cancel(voice), (0, String::new()));
    assert!(log.wait_for(FINISHED, 1));
    assert!(log.count(SPEECH) < 2000);
    assert_eq!(log.count(ERROR), 0);
    unload(voice);
}

#[test]
fn rule181_cancel_with_nothing_running_is_a_no_op_and_does_not_poison_the_next_request() {
    let voice = voice_with(Script::Stream {
        chunks: 3,
        sleep_ms: 1,
    });
    assert_eq!(cancel(voice), (0, String::new()));
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 0, log)).0,
        0
    );
    assert_eq!(log.types(), vec![SPEECH, FINISHED]);
    // After a request ended its token is gone: a late cancel changes nothing.
    assert_eq!(cancel(voice), (0, String::new()));
    let again = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 0, again)).0,
        0
    );
    assert_eq!(again.types(), vec![SPEECH, FINISHED]);
    unload(voice);
}

#[test]
fn rule181_cancel_does_not_interrupt_lazy_or_parallel_requests() {
    let voice = voice_with(Script::Speak);
    for mode in [synth_mode::SYNTH_MODE_LAZY, synth_mode::SYNTH_MODE_PARALLEL] {
        let log = EventLog::leak();
        assert_eq!(cancel(voice), (0, String::new()));
        assert_eq!(speak(voice, &params(mode, 0, log)).0, 0);
        assert_eq!(log.types(), vec![SPEECH, FINISHED]);
    }
    unload(voice);
}

#[test]
fn rule181_cancel_reaches_only_the_latest_realtime_request() {
    let voice = voice_with(Script::Stream {
        chunks: 2000,
        sleep_ms: 5,
    });
    let first = EventLog::leak();
    let second = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 1, first)).0,
        0
    );
    assert!(first.wait_for(SPEECH, 1));
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 1, second)).0,
        0
    );
    assert!(second.wait_for(SPEECH, 1));

    assert_eq!(cancel(voice), (0, String::new()));
    assert!(second.wait_for(FINISHED, 1));
    let seen = first.count(SPEECH);
    wait_until("the first request to keep streaming", || {
        first.count(SPEECH) >= seen + 5
    });
    assert_eq!(first.count(FINISHED), 0);

    // Unload stops the remaining stream at its next chunk.
    unload(voice);
}

#[test]
fn rule126_speak_to_file_writes_a_wav_needs_no_callback_and_returns_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.wav");
    let path_c = CString::new(path.to_str().unwrap()).unwrap();
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    p.callback = None;
    let mut error = ExternError::default();
    // SAFETY: live voice, valid strings and params.
    let written = unsafe {
        libdengjenSpeakToFile(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            &p,
            FfiStr::from_raw(path_c.as_ptr()),
            &mut error,
        )
    };
    assert_eq!(written, 1);
    assert_eq!(take(error), (0, String::new()));
    let bytes = std::fs::read(&path).unwrap();
    assert_wav(&bytes, 16000, 150);
    assert!(log.types().is_empty());
    unload(voice);
}

#[test]
fn rule126_speak_to_file_write_failure_is_reported_not_success() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no_such_dir").join("out.wav");
    let path_c = CString::new(missing.to_str().unwrap()).unwrap();
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    let mut error = ExternError::default();
    // SAFETY: live voice, valid strings and params.
    let written = unsafe {
        libdengjenSpeakToFile(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            &p,
            FfiStr::from_raw(path_c.as_ptr()),
            &mut error,
        )
    };
    assert_eq!(written, 0);
    let (code, message) = take(error);
    assert_ne!(code, 0);
    assert!(!message.is_empty());
    assert!(!missing.exists());
    unload(voice);
}

#[test]
fn rule183_events_can_be_freed_and_free_string_accepts_error_text() {
    // `record_event` frees every event through `libdengjenFreeSynthesisEvent`; an error event
    // carries its code and an empty payload.
    let voice = voice_with(Script::FailSpeak(2));
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 0, log)).0,
        0
    );
    let entries = log.entries.lock().unwrap();
    assert_eq!(
        (entries[0].0, entries[0].1, entries[0].2.len()),
        (ERROR, 23, 0)
    );
    drop(entries);
    unload(voice);
}
