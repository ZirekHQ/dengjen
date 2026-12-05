use super::*;

#[test]
fn synthesis_event_with_speech_carries_the_pcm_bytes_and_a_null_error_pointer() {
    let event = SynthesisEvent::with_speech(vec![1, 2, 3, 4]);

    assert_eq!(event.event_type, synth_event::SYNTH_EVENT_SPEECH);
    assert!(event.error_ptr.is_null());
    assert_eq!(event.len, 4);

    // SAFETY: `event.data`/`event.len` were just produced by `with_speech` from a
    // 4-byte `Vec`, so the pointer is valid for exactly that many reads.
    let bytes = unsafe { std::slice::from_raw_parts(event.data, event.len as usize) };
    assert_eq!(bytes, &[1, 2, 3, 4]);

    // SAFETY: `event` came from `with_speech`, one of the constructors
    // `libdengjenFreeSynthesisEvent`'s `# Safety` doc covers; `error_ptr` is
    // null on this path so there's no message to leak.
    unsafe { libdengjenFreeSynthesisEvent(event) };
}

#[test]
fn synthesis_event_with_error_carries_a_non_null_error_pointer_and_empty_data() {
    let event = SynthesisEvent::with_error(DengjenFFIError::invalid_utf8());

    assert_eq!(event.event_type, synth_event::SYNTH_EVENT_ERROR);
    assert!(!event.error_ptr.is_null());
    assert_eq!(event.len, 0);

    // SAFETY: `event.error_ptr` was just boxed by `with_error` and asserted non-null above;
    // it isn't freed until `libdengjenFreeSynthesisEvent` below.
    let code = unsafe { (*event.error_ptr).get_code().code() };
    assert_eq!(code, error_codes::INVALID_UTF8_SEQUENCE);

    // SAFETY: `event` came from `with_error`, one of the constructors
    // `libdengjenFreeSynthesisEvent`'s `# Safety` doc covers; this reclaims both the
    // leaked data slice and the boxed `ExternError` — message included — exactly once.
    unsafe { libdengjenFreeSynthesisEvent(event) };
}

#[test]
fn synthesis_event_with_finished_carries_a_null_error_pointer_and_empty_data() {
    let event = SynthesisEvent::with_finished();

    assert_eq!(event.event_type, synth_event::SYNTH_EVENT_FINISHED);
    assert!(event.error_ptr.is_null());
    assert_eq!(event.len, 0);

    // SAFETY: see `synthesis_event_with_speech_...` above — same shape, no error to leak.
    unsafe { libdengjenFreeSynthesisEvent(event) };
}

extern "C" fn noop_callback(_event: SynthesisEvent, _user_data: *mut c_void) -> u8 {
    0
}

#[test]
fn as_synth_output_config_carries_over_all_fields() {
    let params = SynthesisParams {
        struct_size: SYNTHESIS_PARAMS_V1_SIZE,
        mode: synth_mode::SYNTH_MODE_LAZY,
        rate: 60,
        volume: 80,
        pitch: 40,
        appended_silence_ms: 250,
        callback: Some(noop_callback),
        nonblocking: 0,
        user_data: std::ptr::null_mut(),
    };

    let config = params.as_synth_output_config();

    assert_eq!(config.rate, Some(60));
    assert_eq!(config.volume, Some(80));
    assert_eq!(config.pitch, Some(40));
    assert_eq!(config.appended_silence_ms, Some(250));
}

#[test]
fn as_piper_synth_config_carries_over_speaker_and_synthesis_tuning_fields() {
    let synth_config = PiperSynthConfig {
        speaker: 3,
        length_scale: 1.2,
        noise_scale: 0.5,
        noise_w: 0.9,
    };

    let piper_config = synth_config.as_piper_synth_config();

    assert_eq!(piper_config.speaker, Some(3));
    assert_eq!(piper_config.length_scale, 1.2);
    assert_eq!(piper_config.noise_scale, 0.5);
    assert_eq!(piper_config.noise_w, 0.9);
}

#[test]
fn as_piper_synth_config_treats_speaker_zero_as_a_real_speaker_not_unset() {
    let synth_config = PiperSynthConfig {
        speaker: 0,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    };
    assert_eq!(synth_config.as_piper_synth_config().speaker, Some(0));
}

#[test]
fn as_piper_synth_config_maps_the_sentinel_to_no_speaker() {
    let synth_config = PiperSynthConfig {
        speaker: PIPER_SYNTH_CONFIG_NO_SPEAKER,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    };
    assert_eq!(synth_config.as_piper_synth_config().speaker, None);
}
