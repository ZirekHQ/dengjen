//! The library guards against unload during any speech call, use after unload and double unload.
mod support;
use std::ffi::CString;
use support::*;

const INVALID_HANDLE: i32 = -1000;

#[test]
fn rule157_invalid_handle_is_the_ffi_support_code_minus_1000() {
    assert_eq!(
        ffi_support::ErrorCode::INVALID_HANDLE.code(),
        INVALID_HANDLE
    );
}

fn assert_every_call_reports_invalid_handle(voice: *mut DengjenVoice) {
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    assert_eq!(INVALID_HANDLE, -1000);
    assert_eq!(speak(voice, &p).0, INVALID_HANDLE, "speak");
    assert_eq!(cancel(voice).0, INVALID_HANDLE, "cancel");

    let mut info = AudioInfo {
        sample_rate: 9,
        num_channels: 9,
        sample_width: 9,
    };
    let mut error = ExternError::default();
    // SAFETY: the handle is a stale token; the library must reject it without dereferencing.
    unsafe { libdengjenGetAudioInfo(voice, &mut info, &mut error) };
    assert_eq!(take(error).0, INVALID_HANDLE, "audio info");
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (9, 9, 9)
    );

    let mut error = ExternError::default();
    // SAFETY: as above.
    assert!(unsafe { libdengjenGetPiperDefaultSynthConfig(voice, &mut error) }.is_null());
    assert_eq!(take(error).0, INVALID_HANDLE, "default config");

    let mut error = ExternError::default();
    let config = piper_config(PiperConfigView {
        speaker: 0,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    });
    // SAFETY: as above.
    unsafe { libdengjenSetPiperSynthConfig(voice, config, &mut error) };
    assert_eq!(take(error).0, INVALID_HANDLE, "set config");

    let mut error = ExternError::default();
    // SAFETY: as above.
    unsafe {
        libdengjenSetSynthesisParameter(voice, FfiStr::from_raw(c"k".as_ptr()), 1.0, &mut error)
    };
    assert_eq!(take(error).0, INVALID_HANDLE, "set parameter");

    let mut value = 3.0_f32;
    let mut error = ExternError::default();
    // SAFETY: as above.
    let got = unsafe {
        libdengjenGetSynthesisParameter(
            voice,
            FfiStr::from_raw(c"k".as_ptr()),
            &mut value,
            &mut error,
        )
    };
    assert!(!got);
    assert_eq!(take(error).0, INVALID_HANDLE, "get parameter");
    assert_eq!(value, 3.0);

    let mut error = ExternError::default();
    // SAFETY: as above.
    let written = unsafe {
        libdengjenSpeakToFile(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            &p,
            FfiStr::from_raw(c"x.wav".as_ptr()),
            &mut error,
        )
    };
    assert_eq!(written, 0);
    assert_eq!(take(error).0, INVALID_HANDLE, "speak to file");
    assert!(log.types().is_empty());
}

#[test]
fn rule157_use_after_unload_writes_invalid_handle_for_every_function() {
    let voice = voice_with(Script::Speak);
    unload(voice);
    assert_every_call_reports_invalid_handle(voice);
}

#[test]
fn rule157_second_unload_of_the_same_handle_is_a_no_op() {
    let voice = voice_with(Script::Speak);
    unload(voice);
    unload(voice);
    unload(voice);
    assert_every_call_reports_invalid_handle(voice);
}

#[test]
fn rule157_a_live_voice_is_unaffected_by_unloading_another() {
    let kept = voice_with(Script::Speak);
    let gone = voice_with(Script::Speak);
    unload(gone);
    let log = EventLog::leak();
    assert_eq!(
        speak(kept, &params(synth_mode::SYNTH_MODE_LAZY, 0, log)).0,
        0
    );
    assert_eq!(
        log.types(),
        vec![
            synth_event::SYNTH_EVENT_SPEECH,
            synth_event::SYNTH_EVENT_FINISHED
        ]
    );
    unload(kept);
}

#[test]
fn rule157_unload_waits_for_a_blocking_speak_on_another_thread() {
    static ORDER: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let gate = Gate::leak(0, &ORDER);
    let voice = voice_with(Script::Gate(gate));
    let log = EventLog::leak();
    let handle = SendPtr(voice);
    let speaker = std::thread::spawn(move || {
        let handle = handle;
        speak(handle.0, &params(synth_mode::SYNTH_MODE_LAZY, 0, log))
    });
    wait_until("the blocking speak to start", || {
        !ORDER.lock().unwrap().is_empty()
    });

    let unloaded = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&unloaded);
    let handle = SendPtr(voice);
    let unloader = std::thread::spawn(move || {
        let handle = handle;
        unload(handle.0);
        flag.store(true, Ordering::SeqCst);
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !unloaded.load(Ordering::SeqCst),
        "unload returned while a blocking speak was running"
    );

    gate.released.store(true, Ordering::SeqCst);
    wait_until("the unload to return", || unloaded.load(Ordering::SeqCst));
    let (code, _) = speaker.join().unwrap();
    assert!(
        code == 0 || code == INVALID_HANDLE,
        "blocking speak ended safely, code {code}"
    );
    unloader.join().unwrap();
    assert_every_call_reports_invalid_handle(voice);
}

#[test]
fn rule157_unload_waits_for_a_blocking_speak_to_file_on_another_thread() {
    static ORDER: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let dir = tempfile::tempdir().unwrap();
    let path = CString::new(dir.path().join("late.wav").to_str().unwrap()).unwrap();
    let gate = Gate::leak(0, &ORDER);
    let voice = voice_with(Script::Gate(gate));
    let handle = SendPtr(voice);
    let writer = std::thread::spawn(move || {
        let handle = handle;
        let log = EventLog::leak();
        let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
        let mut error = ExternError::default();
        // SAFETY: valid strings and params; the handle stays registered until unloaded.
        let written = unsafe {
            libdengjenSpeakToFile(
                handle.0,
                FfiStr::from_raw(c"hello".as_ptr()),
                &p,
                FfiStr::from_raw(path.as_ptr()),
                &mut error,
            )
        };
        (written, take(error).0)
    });
    wait_until("the blocking speak-to-file to start", || {
        !ORDER.lock().unwrap().is_empty()
    });

    let unloaded = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&unloaded);
    let handle = SendPtr(voice);
    let unloader = std::thread::spawn(move || {
        let handle = handle;
        unload(handle.0);
        flag.store(true, Ordering::SeqCst);
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !unloaded.load(Ordering::SeqCst),
        "unload returned while speak-to-file was running"
    );
    gate.released.store(true, Ordering::SeqCst);
    wait_until("the unload to return", || unloaded.load(Ordering::SeqCst));
    assert_eq!(writer.join().unwrap(), (1, 0));
    unloader.join().unwrap();
}

#[test]
fn rule157_unload_stops_a_blocking_stream_on_another_thread_at_the_next_chunk() {
    let voice = voice_with(Script::Stream {
        chunks: 2000,
        sleep_ms: 5,
    });
    let log = EventLog::leak();
    let handle = SendPtr(voice);
    let speaker = std::thread::spawn(move || {
        let handle = handle;
        speak(handle.0, &params(synth_mode::SYNTH_MODE_LAZY, 0, log)).0
    });
    assert!(log.wait_for(synth_event::SYNTH_EVENT_SPEECH, 1));
    let target = SendPtr(voice);
    within_deadline("unload during a blocking stream", move || {
        let handle = target;
        unload(handle.0);
    });
    let settled = log.entries.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        log.entries.lock().unwrap().len(),
        settled,
        "no event after unload returned"
    );
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) < 2000);
    let code = speaker.join().unwrap();
    assert!(code == 0 || code == INVALID_HANDLE);
}

static OWN: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_own_voice_in_blocking_callback(
    event: SynthesisEvent,
    user_data: *mut c_void,
) -> u8 {
    let own = OWN.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        unload(own);
    }
    record_event(event, user_data)
}

#[test]
fn rule157_unload_from_its_own_blocking_callback_returns_and_the_call_ends_safely() {
    let voice = voice_with(Script::Stream {
        chunks: 5,
        sleep_ms: 1,
    });
    OWN.store(voice, Ordering::SeqCst);
    let log = EventLog::leak();
    let handle = SendPtr(voice);
    within_deadline("self-unload inside a blocking speak", move || {
        let handle = handle;
        let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
        p.callback = Some(unload_own_voice_in_blocking_callback);
        assert_eq!(speak(handle.0, &p).0, 0);
    });
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) >= 1);
    assert_every_call_reports_invalid_handle(voice);
}
