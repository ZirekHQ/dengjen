use super::*;

#[cfg(feature = "ort-dylib")]
#[test]
fn libdengjen_set_ort_dylib_path_with_a_null_error_slot_does_nothing() {
    let path = FfiStr::from_cstr(c"/nonexistent/libonnxruntime.so");
    // SAFETY: a null error slot is part of the contract.
    unsafe { libdengjenSetOrtDylibPath(path, std::ptr::null_mut()) };
}

#[test]
fn libdengjen_load_voice_from_config_path_with_a_null_error_slot_does_nothing() {
    let path = FfiStr::from_cstr(c"/nonexistent/voice.json");
    // SAFETY: a null error slot is part of the contract.
    let voice = unsafe { libdengjenLoadVoiceFromConfigPath(path, std::ptr::null_mut()) };
    assert!(voice.is_null());
}

#[test]
fn libdengjen_get_audio_info_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    let mut info = AudioInfo {
        sample_rate: 7,
        num_channels: 7,
        sample_width: 7,
    };
    // SAFETY: both pointers are live, and a null error slot is part of the contract.
    unsafe { libdengjenGetAudioInfo(&mut voice, &mut info, std::ptr::null_mut()) };
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (7, 7, 7)
    );
}

#[test]
fn libdengjen_get_piper_default_synth_config_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    // SAFETY: `voice` is live, and a null error slot is part of the contract.
    let config = unsafe { libdengjenGetPiperDefaultSynthConfig(&mut voice, std::ptr::null_mut()) };
    assert!(config.is_null());
}

#[test]
fn libdengjen_set_piper_synth_config_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    let config = PiperSynthConfig {
        speaker: PIPER_SYNTH_CONFIG_NO_SPEAKER,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    };
    // SAFETY: `voice` is live, and a null error slot is part of the contract.
    unsafe { libdengjenSetPiperSynthConfig(&mut voice, config, std::ptr::null_mut()) };
    assert!(voice.get_fallback_synthesis_config().unwrap().is_none());
}

#[test]
fn libdengjen_set_synthesis_parameter_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    let key = FfiStr::from_cstr(c"custom_knob");
    // SAFETY: `voice` is live, and a null error slot is part of the contract.
    unsafe { libdengjenSetSynthesisParameter(&mut voice, key, 1.25, std::ptr::null_mut()) };
    assert!(voice.get_fallback_synthesis_config().unwrap().is_none());
}

#[test]
fn libdengjen_get_synthesis_parameter_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    let key = FfiStr::from_cstr(c"custom_knob");
    let mut value: f32 = 7.0;
    // SAFETY: both pointers are live, and a null error slot is part of the contract.
    let found = unsafe {
        libdengjenGetSynthesisParameter(&mut voice, key, &mut value, std::ptr::null_mut())
    };
    assert!(!found);
    assert_eq!(value, 7.0);
}

#[test]
fn libdengjen_speak_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    let params = synth_params();
    let text = FfiStr::from_cstr(c"Silav");
    // SAFETY: all pointers are live, and a null error slot is part of the contract.
    unsafe { libdengjenSpeak(&mut voice, text, &params, std::ptr::null_mut()) };
}

#[test]
fn libdengjen_cancel_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    // SAFETY: `voice` is live, and a null error slot is part of the contract.
    unsafe { libdengjenCancel(&mut voice, std::ptr::null_mut()) };
}

#[test]
fn libdengjen_speak_to_file_with_a_null_error_slot_does_nothing() {
    let mut voice = fake_voice();
    let params = synth_params();
    let dir = std::env::temp_dir().join(format!(
        "dengjen_capi_null_error_slot_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.wav");
    let file = c_str(path.to_str().unwrap());
    let text = FfiStr::from_cstr(c"Silav");
    // SAFETY: all pointers are live, and a null error slot is part of the contract.
    let written = unsafe {
        libdengjenSpeakToFile(
            &mut voice,
            text,
            &params,
            FfiStr::from_cstr(&file),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(written, 0);
    assert!(!path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
