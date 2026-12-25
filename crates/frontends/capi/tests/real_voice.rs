//! End-to-end behaviour with real Piper voices.
//!
//! `LIBDENGJEN_TEST_PIPER_STD` = path of the standard voice config (`model.onnx.json`),
//! `LIBDENGJEN_TEST_PIPER_RT` = path of the real-time voice config (`config.json`). An unset
//! variable self-skips with a printed message; a set variable whose voice fails to load fails.
mod support;
use std::ffi::{CStr, CString};
use support::*;

const TEXT: &CStr = c"Hello world. This is a test.";

fn load(variable: &str) -> Option<*mut DengjenVoice> {
    let Some(path) = std::env::var_os(variable) else {
        println!("SKIP: {variable} is not set");
        return None;
    };
    let path = CString::new(path.to_str().expect("voice path is UTF-8")).unwrap();
    let mut error = ExternError::default();
    // SAFETY: valid NUL-terminated path.
    let voice =
        unsafe { libdengjenLoadVoiceFromConfigPath(FfiStr::from_raw(path.as_ptr()), &mut error) };
    let (code, message) = take(error);
    assert!(
        !voice.is_null() && code == 0,
        "{variable} is set but the voice failed to load: {code} {message}"
    );
    Some(voice)
}

fn speak_all(voice: *mut DengjenVoice, mode: i32, nonblocking: u8) -> (Vec<u8>, usize) {
    let log = EventLog::leak();
    let (code, message) = speak_c(voice, TEXT.as_ptr(), &params(mode, nonblocking, log));
    assert_eq!((code, message.as_str()), (0, ""));
    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert_eq!(log.count(synth_event::SYNTH_EVENT_ERROR), 0);
    let types = log.types();
    assert_eq!(types.last(), Some(&synth_event::SYNTH_EVENT_FINISHED));
    let speech = log.speech();
    assert!(!speech.is_empty());
    assert_eq!(types.len(), speech.len() + 1);
    // SPEECH payloads are raw 16-bit PCM, not WAV files.
    for chunk in &speech {
        assert_eq!(chunk.len() % 2, 0);
    }
    (speech.concat(), speech.len())
}

#[test]
fn rule127_128_183_std_voice_lazy_parallel_batched_blocking_and_nonblocking() {
    let Some(voice) = load("LIBDENGJEN_TEST_PIPER_STD") else {
        return;
    };
    for (name, mode) in [
        ("lazy", synth_mode::SYNTH_MODE_LAZY),
        ("parallel", synth_mode::SYNTH_MODE_PARALLEL),
        ("batched", synth_mode::SYNTH_MODE_BATCHED),
    ] {
        for (suffix, nonblocking) in [("blocking", 0), ("nonblocking", 1)] {
            let (bytes, chunks) = speak_all(voice, mode, nonblocking);
            println!("{name}-{suffix}: {chunks} chunks, {} bytes", bytes.len());
        }
    }
    unload(voice);
}

#[test]
fn rule039_125_rt_voice_realtime_streams_chunks_then_finished() {
    let Some(voice) = load("LIBDENGJEN_TEST_PIPER_RT") else {
        return;
    };
    for (suffix, nonblocking) in [("blocking", 0), ("nonblocking", 1)] {
        let (bytes, chunks) = speak_all(voice, synth_mode::SYNTH_MODE_REALTIME, nonblocking);
        println!("realtime-{suffix}: {chunks} chunks, {} bytes", bytes.len());
    }
    unload(voice);
}

#[test]
fn rule126_std_voice_speak_to_file_writes_a_wav() {
    let Some(voice) = load("LIBDENGJEN_TEST_PIPER_STD") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.wav");
    let path_c = CString::new(path.to_str().unwrap()).unwrap();
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    p.callback = None;
    let mut error = ExternError::default();
    // SAFETY: live voice, valid strings and params.
    let written = unsafe {
        libdengjenSpeakToFile(
            voice,
            FfiStr::from_raw(TEXT.as_ptr()),
            &p,
            FfiStr::from_raw(path_c.as_ptr()),
            &mut error,
        )
    };
    assert_eq!((written, take(error).0), (1, 0));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert!(bytes.len() > 1000);
    unload(voice);
}

#[test]
fn rule038_std_voice_rate_changes_the_audio() {
    let Some(voice) = load("LIBDENGJEN_TEST_PIPER_STD") else {
        return;
    };
    let mut sizes = Vec::new();
    for rate in [20_u8, 50, 90] {
        let log = EventLog::leak();
        let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
        p.rate = rate;
        assert_eq!(speak_c(voice, TEXT.as_ptr(), &p).0, 0);
        sizes.push((rate, log.speech().concat().len()));
    }
    println!("rate sizes: {sizes:?}");
    assert!(
        sizes[0].1 != sizes[1].1 || sizes[1].1 != sizes[2].1,
        "rate has no effect: {sizes:?}"
    );
    unload(voice);
}

#[test]
fn rule149_124_std_voice_audio_info_default_and_fallback_config() {
    let Some(voice) = load("LIBDENGJEN_TEST_PIPER_STD") else {
        return;
    };
    let mut info = AudioInfo {
        sample_rate: 0,
        num_channels: 0,
        sample_width: 0,
    };
    let mut error = ExternError::default();
    // SAFETY: live voice and valid out pointers.
    unsafe { libdengjenGetAudioInfo(voice, &mut info, &mut error) };
    assert_eq!(take(error).0, 0);
    assert!(info.sample_rate >= 8000 && info.num_channels == 1 && info.sample_width == 2);

    let mut error = ExternError::default();
    // SAFETY: live voice.
    let config = unsafe { libdengjenGetPiperDefaultSynthConfig(voice, &mut error) };
    assert_eq!(take(error).0, 0);
    // SAFETY: the pointer is null or came from the library, and `PiperConfigView` is the layout
    // twin of `PiperSynthConfig`.
    let view = unsafe { config.cast::<PiperConfigView>().as_ref() }
        .copied()
        .expect("the library returned no default config");
    println!("default piper config: {view:?}");
    assert!(view.length_scale > 0.0 && view.noise_scale > 0.0 && view.noise_w > 0.0);
    // SAFETY: allocated by the library and freed once.
    unsafe { libdengjenFreePiperSynthConfig(config) };

    // The default speaker is NO_SPEAKER, and this single-speaker voice rejects an
    // explicit speaker 0 with INVALID_CONFIGURATION (24).
    assert_eq!(view.speaker, PIPER_SYNTH_CONFIG_NO_SPEAKER);
    let mut error = ExternError::default();
    let rejected = piper_config(PiperConfigView {
        speaker: 0,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    });
    // SAFETY: live voice.
    unsafe { libdengjenSetPiperSynthConfig(voice, rejected, &mut error) };
    assert_eq!(take(error).0, 24);

    for speaker in [PIPER_SYNTH_CONFIG_NO_SPEAKER] {
        let mut error = ExternError::default();
        let set = piper_config(PiperConfigView {
            speaker,
            length_scale: 1.25,
            noise_scale: 0.5,
            noise_w: 0.75,
        });
        // SAFETY: live voice.
        unsafe { libdengjenSetPiperSynthConfig(voice, set, &mut error) };
        assert_eq!(take(error).0, 0, "speaker {speaker}");
        for (key, expected) in [
            ("length_scale", 1.25_f32),
            ("noise_scale", 0.5),
            ("noise_w", 0.75),
        ] {
            let key_c = CString::new(key).unwrap();
            let mut out = 0.0_f32;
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
            assert_eq!(out, expected);
            assert_eq!(take(error).0, 0);
        }
    }
    unload(voice);
}

#[test]
fn rule124_std_voice_set_synthesis_parameter_changes_the_output() {
    let Some(voice) = load("LIBDENGJEN_TEST_PIPER_STD") else {
        return;
    };
    let speak_at = |length_scale: f32| {
        let mut error = ExternError::default();
        // SAFETY: live voice and valid key.
        unsafe {
            libdengjenSetSynthesisParameter(
                voice,
                FfiStr::from_raw(c"length_scale".as_ptr()),
                length_scale,
                &mut error,
            )
        };
        assert_eq!(take(error).0, 0);
        speak_all(voice, synth_mode::SYNTH_MODE_LAZY, 0).0
    };
    let before = speak_at(1.0);
    let after = speak_at(2.0);
    assert!(
        after.len() > before.len(),
        "length_scale 2.0 must lengthen the audio"
    );
    unload(voice);
}
