//! ABI contract: version, struct size, null error slot, null pointers, UTF-8.
mod support;
use std::ffi::CString;
use support::*;

#[repr(C)]
struct ErrorView {
    code: i32,
    message: *mut c_char,
}

#[test]
fn rule091_abi_version_is_one_and_matches_the_constant() {
    assert_eq!(DENGJEN_ABI_VERSION, 1);
    assert_eq!(libdengjenAbiVersion(), 1);
}

/// The bindings refuse a library whose `libdengjenAbiVersion()` differs from the header's
/// `DENGJEN_ABI_VERSION`, so the shipped header and the library must agree.
#[test]
fn rule086_library_reports_the_abi_version_the_shipped_header_declares() {
    let header_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("libdengjen.h");
    let header = std::fs::read_to_string(&header_path).unwrap();
    let declared: Vec<u32> = header
        .lines()
        .filter_map(|line| line.trim().strip_prefix("#define DENGJEN_ABI_VERSION "))
        .map(|value| value.trim().parse().unwrap())
        .collect();
    assert_eq!(
        declared,
        [1],
        "{} must define DENGJEN_ABI_VERSION once",
        header_path.display()
    );
    assert_eq!(libdengjenAbiVersion(), declared[0]);
}

#[test]
fn rule091_v1_struct_size_is_the_end_of_the_last_field() {
    let expected = std::mem::offset_of!(SynthesisParams, user_data) + std::mem::size_of::<usize>();
    assert_eq!(v1_size() as usize, expected);
    assert!(v1_size() as usize <= std::mem::size_of::<SynthesisParams>());
}

#[test]
fn rule091_struct_size_below_v1_is_invalid_configuration_24() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    for declared in [0, 1, v1_size() - 1] {
        let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
        p.struct_size = declared;
        let (code, message) = speak(voice, &p);
        assert_eq!(code, 24, "declared {declared}");
        assert_eq!(
            message,
            format!(
                "params.struct_size is {declared}, but at least {} bytes are required; set it to sizeof(SynthesisParams)",
                v1_size()
            )
        );
    }
    assert!(log.types().is_empty());
    unload(voice);
}

#[test]
fn rule091_struct_size_below_v1_is_rejected_by_speak_to_file_too() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    p.struct_size = v1_size() - 1;
    let mut error = ExternError::default();
    // SAFETY: live voice, valid strings and params.
    let written = unsafe {
        libdengjenSpeakToFile(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            &p,
            FfiStr::from_raw(c"unused.wav".as_ptr()),
            &mut error,
        )
    };
    assert_eq!(written, 0);
    assert_eq!(take(error).0, 24);
    unload(voice);
}

#[test]
fn rule091_exactly_v1_size_reads_every_field() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 1, log);
    assert_eq!(p.struct_size, v1_size());
    assert_eq!(speak(voice, &p), (0, String::new()));
    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert_eq!(log.count(synth_event::SYNTH_EVENT_SPEECH), 1);
    unload(voice);
}

#[test]
fn rule091_struct_size_larger_than_the_library_struct_is_accepted() {
    #[repr(C)]
    struct Future {
        base: SynthesisParams,
        appended: [u8; 64],
    }
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let future = Future {
        base: SynthesisParams {
            struct_size: std::mem::size_of::<Future>() as u32,
            ..params(synth_mode::SYNTH_MODE_LAZY, 0, log)
        },
        appended: [0xAB; 64],
    };
    assert_eq!(future.appended[0], 0xAB);
    let mut error = ExternError::default();
    // SAFETY: `Future` starts with a `SynthesisParams` and `struct_size` states its true size.
    unsafe {
        libdengjenSpeak(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            std::ptr::from_ref(&future).cast::<SynthesisParams>(),
            &mut error,
        )
    };
    assert_eq!(take(error), (0, String::new()));
    assert_eq!(
        log.types(),
        vec![
            synth_event::SYNTH_EVENT_SPEECH,
            synth_event::SYNTH_EVENT_FINISHED
        ]
    );
    unload(voice);
}

#[test]
fn rule122_null_error_slot_makes_every_function_a_no_op() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    let mut info = AudioInfo {
        sample_rate: 7,
        num_channels: 7,
        sample_width: 7,
    };
    let mut value = -1.0_f32;
    let dir = tempfile::tempdir().unwrap();
    let wav = CString::new(dir.path().join("none.wav").to_str().unwrap()).unwrap();
    // SAFETY: every pointer is valid or null as each function documents; a null `out_error`
    // is the case under test.
    unsafe {
        let none: *mut ExternError = std::ptr::null_mut();
        assert!(
            libdengjenLoadVoiceFromConfigPath(FfiStr::from_raw(c"/x".as_ptr()), none).is_null()
        );
        libdengjenGetAudioInfo(voice, &mut info, none);
        assert!(libdengjenGetPiperDefaultSynthConfig(voice, none).is_null());
        libdengjenSetPiperSynthConfig(
            voice,
            piper_config(PiperConfigView {
                speaker: 1,
                length_scale: 2.0,
                noise_scale: 3.0,
                noise_w: 4.0,
            }),
            none,
        );
        libdengjenSetSynthesisParameter(voice, FfiStr::from_raw(c"k".as_ptr()), 5.0, none);
        assert!(!libdengjenGetSynthesisParameter(
            voice,
            FfiStr::from_raw(c"k".as_ptr()),
            &mut value,
            none
        ));
        libdengjenSpeak(voice, FfiStr::from_raw(c"hello".as_ptr()), &p, none);
        libdengjenCancel(voice, none);
        assert_eq!(
            libdengjenSpeakToFile(
                voice,
                FfiStr::from_raw(c"hello".as_ptr()),
                &p,
                FfiStr::from_raw(wav.as_ptr()),
                none
            ),
            0
        );
    }
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (7, 7, 7)
    );
    assert_eq!(value, -1.0);
    assert!(log.types().is_empty());
    assert!(!dir.path().join("none.wav").exists());
    // The set did nothing either: the key is still absent.
    let mut error = ExternError::default();
    // SAFETY: live voice and valid out pointers.
    let present = unsafe {
        libdengjenGetSynthesisParameter(
            voice,
            FfiStr::from_raw(c"k".as_ptr()),
            &mut value,
            &mut error,
        )
    };
    assert!(!present);
    assert_eq!(take(error).0, 0);
    unload(voice);
}

#[test]
fn rule122_null_voice_writes_null_pointer_22_naming_voice_ptr() {
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    let expected = "parameter `voice_ptr` must not be null";
    let null: *mut DengjenVoice = std::ptr::null_mut();
    let mut info = AudioInfo {
        sample_rate: 0,
        num_channels: 0,
        sample_width: 0,
    };
    let mut value = 0.0_f32;
    let mut error = ExternError::default();
    // SAFETY: null voice is the case under test; other pointers are valid.
    unsafe { libdengjenGetAudioInfo(null, &mut info, &mut error) };
    assert_eq!(take(error), (22, expected.to_string()));
    let mut error = ExternError::default();
    // SAFETY: as above.
    assert!(unsafe { libdengjenGetPiperDefaultSynthConfig(null, &mut error) }.is_null());
    assert_eq!(take(error), (22, expected.to_string()));
    let mut error = ExternError::default();
    let config = piper_config(PiperConfigView {
        speaker: 0,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    });
    // SAFETY: as above.
    unsafe { libdengjenSetPiperSynthConfig(null, config, &mut error) };
    assert_eq!(take(error), (22, expected.to_string()));
    let mut error = ExternError::default();
    // SAFETY: as above.
    unsafe {
        libdengjenSetSynthesisParameter(null, FfiStr::from_raw(c"k".as_ptr()), 1.0, &mut error)
    };
    assert_eq!(take(error), (22, expected.to_string()));
    let mut error = ExternError::default();
    // SAFETY: as above.
    let got = unsafe {
        libdengjenGetSynthesisParameter(
            null,
            FfiStr::from_raw(c"k".as_ptr()),
            &mut value,
            &mut error,
        )
    };
    assert!(!got);
    assert_eq!(take(error), (22, expected.to_string()));
    assert_eq!(speak(null, &p), (22, expected.to_string()));
    assert_eq!(cancel(null), (22, expected.to_string()));
    let mut error = ExternError::default();
    // SAFETY: as above.
    let written = unsafe {
        libdengjenSpeakToFile(
            null,
            FfiStr::from_raw(c"hello".as_ptr()),
            &p,
            FfiStr::from_raw(c"x.wav".as_ptr()),
            &mut error,
        )
    };
    assert_eq!(written, 0);
    assert_eq!(take(error), (22, expected.to_string()));
}

#[test]
fn rule122_null_out_pointers_and_params_name_their_parameter() {
    let voice = voice_with(Script::Speak);
    let mut error = ExternError::default();
    // SAFETY: null `audio_info_ptr` is the case under test.
    unsafe { libdengjenGetAudioInfo(voice, std::ptr::null_mut(), &mut error) };
    assert_eq!(
        take(error),
        (22, "parameter `audio_info_ptr` must not be null".into())
    );

    let mut error = ExternError::default();
    // SAFETY: null `out_value_ptr` is the case under test.
    let got = unsafe {
        libdengjenGetSynthesisParameter(
            voice,
            FfiStr::from_raw(c"k".as_ptr()),
            std::ptr::null_mut(),
            &mut error,
        )
    };
    assert!(!got);
    assert_eq!(
        take(error),
        (22, "parameter `out_value_ptr` must not be null".into())
    );

    let mut error = ExternError::default();
    // SAFETY: null `params` is the case under test.
    unsafe {
        libdengjenSpeak(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            std::ptr::null(),
            &mut error,
        )
    };
    assert_eq!(
        take(error),
        (22, "parameter `params` must not be null".into())
    );

    let mut error = ExternError::default();
    // SAFETY: null `params` is the case under test.
    let written = unsafe {
        libdengjenSpeakToFile(
            voice,
            FfiStr::from_raw(c"hello".as_ptr()),
            std::ptr::null(),
            FfiStr::from_raw(c"x.wav".as_ptr()),
            &mut error,
        )
    };
    assert_eq!(written, 0);
    assert_eq!(
        take(error),
        (22, "parameter `params` must not be null".into())
    );

    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    p.callback = None;
    assert_eq!(
        speak(voice, &p),
        (22, "parameter `params.callback` must not be null".into())
    );
    unload(voice);
}

#[test]
fn rule123_null_or_invalid_utf8_text_is_20_and_the_text_is_checked_before_the_callback() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    let bad = [0xff_u8, 0xfe, 0x00];
    let message = "input string is not valid UTF-8";
    assert_eq!(speak_c(voice, std::ptr::null(), &p), (20, message.into()));
    assert_eq!(
        speak_c(voice, bad.as_ptr().cast(), &p),
        (20, message.into())
    );
    let mut no_callback = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    no_callback.callback = None;
    assert_eq!(speak_c(voice, std::ptr::null(), &no_callback).0, 20);
    assert!(log.types().is_empty());
    unload(voice);
}

#[test]
fn rule123_126_speak_to_file_rejects_null_or_invalid_text_and_path_with_20() {
    let voice = voice_with(Script::Speak);
    let log = EventLog::leak();
    let p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    let bad = [0xff_u8, 0xfe, 0x00];
    let cases: [(*const c_char, *const c_char); 4] = [
        (std::ptr::null(), c"x.wav".as_ptr()),
        (bad.as_ptr().cast(), c"x.wav".as_ptr()),
        (c"hello".as_ptr(), std::ptr::null()),
        (c"hello".as_ptr(), bad.as_ptr().cast()),
    ];
    for (text, path) in cases {
        let mut error = ExternError::default();
        // SAFETY: pointers are valid or null/invalid UTF-8 on purpose.
        let written = unsafe {
            libdengjenSpeakToFile(
                voice,
                FfiStr::from_raw(text),
                &p,
                FfiStr::from_raw(path),
                &mut error,
            )
        };
        assert_eq!(written, 0);
        assert_eq!(take(error), (20, "input string is not valid UTF-8".into()));
    }
    unload(voice);
}

#[test]
fn rule123_load_voice_null_or_invalid_utf8_path_is_20() {
    let bad = [0xff_u8, 0xfe, 0x00];
    for path in [std::ptr::null(), bad.as_ptr().cast::<c_char>()] {
        let mut error = ExternError::default();
        // SAFETY: null / invalid UTF-8 is the case under test.
        let voice =
            unsafe { libdengjenLoadVoiceFromConfigPath(FfiStr::from_raw(path), &mut error) };
        assert!(voice.is_null());
        assert_eq!(take(error), (20, "input string is not valid UTF-8".into()));
    }
}

#[test]
fn rule123_parameter_keys_null_or_invalid_utf8_are_20() {
    let voice = voice_with(Script::Speak);
    let bad = [0xff_u8, 0xfe, 0x00];
    let mut value = 0.0_f32;
    for key in [std::ptr::null(), bad.as_ptr().cast::<c_char>()] {
        let mut error = ExternError::default();
        // SAFETY: live voice; the key is null/invalid UTF-8 on purpose.
        unsafe { libdengjenSetSynthesisParameter(voice, FfiStr::from_raw(key), 1.0, &mut error) };
        assert_eq!(take(error).0, 20);
        let mut error = ExternError::default();
        // SAFETY: as above.
        let got = unsafe {
            libdengjenGetSynthesisParameter(voice, FfiStr::from_raw(key), &mut value, &mut error)
        };
        assert!(!got);
        assert_eq!(take(error).0, 20);
    }
    unload(voice);
}

#[test]
fn rule222_loading_a_missing_config_reports_a_non_success_code_and_null() {
    let mut error = ExternError::default();
    // SAFETY: valid NUL-terminated path.
    let voice = unsafe {
        libdengjenLoadVoiceFromConfigPath(
            FfiStr::from_raw(c"/nonexistent/dengjen/voice.onnx.json".as_ptr()),
            &mut error,
        )
    };
    assert!(voice.is_null());
    let (code, message) = take(error);
    assert_ne!(code, 0);
    assert_ne!(code, 22);
    assert_ne!(code, 20);
    assert!(!message.is_empty());
}

#[test]
fn rule180_runtime_initialisation_is_reused_by_later_loads() {
    for _ in 0..2 {
        let mut error = ExternError::default();
        // SAFETY: valid NUL-terminated path.
        let voice = unsafe {
            libdengjenLoadVoiceFromConfigPath(
                FfiStr::from_raw(c"/nonexistent/a.json".as_ptr()),
                &mut error,
            )
        };
        assert!(voice.is_null());
        let (code, _) = take(error);
        // The runtime is up (no OPERATION_ERROR about the environment); the failure is the file.
        assert_eq!(code, 17);
    }
}

#[test]
fn rule123_error_message_can_be_freed_with_free_string() {
    let mut error = ExternError::default();
    // SAFETY: null voice is the case under test.
    unsafe { libdengjenGetAudioInfo(std::ptr::null_mut(), std::ptr::null_mut(), &mut error) };
    // SAFETY: `ExternError` is `repr(C)` { i32 code, *mut c_char message }.
    let view = unsafe { std::ptr::read(std::ptr::from_ref(&error).cast::<ErrorView>()) };
    assert_eq!(view.code, 22);
    assert!(!view.message.is_null());
    // SAFETY: the message was allocated by the library for this error and is freed once.
    unsafe { libdengjenFreeString(view.message) };
}

#[test]
fn rule038_prosody_fields_are_always_applied_appended_silence_adds_samples() {
    let voice = voice_with(Script::Speak);
    let plain = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 0, plain)).0,
        0
    );
    let padded = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, padded);
    p.appended_silence_ms = 250;
    assert_eq!(speak(voice, &p).0, 0);
    let plain_bytes = plain.speech().remove(0);
    let padded_bytes = padded.speech().remove(0);
    assert_eq!(padded_bytes.len() - plain_bytes.len(), 2666);
    unload(voice);
}

#[test]
fn rule124_synthesis_parameters_are_not_range_checked_and_round_trip() {
    let voice = voice_with(Script::Speak);
    for (key, value) in [
        ("length_scale", -5.0_f32),
        ("noise_w", 1.0e9),
        ("whatever", 0.0),
    ] {
        let key_c = CString::new(key).unwrap();
        let mut error = ExternError::default();
        // SAFETY: live voice, valid key.
        unsafe {
            libdengjenSetSynthesisParameter(
                voice,
                FfiStr::from_raw(key_c.as_ptr()),
                value,
                &mut error,
            )
        };
        assert_eq!(take(error), (0, String::new()), "{key}");
        let mut out = f32::NAN;
        let mut error = ExternError::default();
        // SAFETY: live voice, valid key and out pointer.
        let got = unsafe {
            libdengjenGetSynthesisParameter(
                voice,
                FfiStr::from_raw(key_c.as_ptr()),
                &mut out,
                &mut error,
            )
        };
        assert!(got, "{key}");
        assert_eq!(out, value);
        assert_eq!(take(error).0, 0);
    }
    let mut out = 42.0_f32;
    let mut error = ExternError::default();
    // SAFETY: as above.
    let got = unsafe {
        libdengjenGetSynthesisParameter(
            voice,
            FfiStr::from_raw(c"absent".as_ptr()),
            &mut out,
            &mut error,
        )
    };
    assert!(!got);
    assert_eq!(out, 42.0);
    assert_eq!(take(error).0, 0);
    unload(voice);
}

#[test]
fn rule149_voice_without_default_settings_reports_24() {
    let voice = voice_with(Script::Speak);
    let mut error = ExternError::default();
    // SAFETY: live voice.
    let config = unsafe { libdengjenGetPiperDefaultSynthConfig(voice, &mut error) };
    assert!(config.is_null());
    assert_eq!(
        take(error),
        (
            24,
            "voice has no default Piper synthesis config to return".into()
        )
    );
    unload(voice);
}

#[test]
fn rule124_piper_config_set_accepts_any_values_and_no_speaker_sentinel() {
    assert_eq!(PIPER_SYNTH_CONFIG_NO_SPEAKER, u32::MAX);
    let voice = voice_with(Script::Speak);
    for speaker in [0, 7, PIPER_SYNTH_CONFIG_NO_SPEAKER] {
        let mut error = ExternError::default();
        let config = piper_config(PiperConfigView {
            speaker,
            length_scale: -1.0,
            noise_scale: 1.0e6,
            noise_w: 0.0,
        });
        // SAFETY: live voice.
        unsafe { libdengjenSetPiperSynthConfig(voice, config, &mut error) };
        assert_eq!(take(error), (0, String::new()), "speaker {speaker}");
    }
    unload(voice);
}

#[test]
fn rule091_audio_info_reports_the_model_format() {
    let voice = voice_with(Script::Speak);
    let mut info = AudioInfo {
        sample_rate: 0,
        num_channels: 0,
        sample_width: 0,
    };
    let mut error = ExternError::default();
    // SAFETY: live voice and valid out pointers.
    unsafe { libdengjenGetAudioInfo(voice, &mut info, &mut error) };
    assert_eq!(take(error).0, 0);
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (16000, 1, 2)
    );
    unload(voice);
}
