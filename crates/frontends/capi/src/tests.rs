use super::*;
use ffi_support::ExternError;

mod null_error_slot;

extern "C" fn noop_callback(_event: SynthesisEvent, _user_data: *mut c_void) -> u8 {
    1
}

fn synth_params() -> SynthesisParams {
    SynthesisParams {
        struct_size: SYNTHESIS_PARAMS_V1_SIZE,
        mode: synth_mode::SYNTH_MODE_LAZY,
        rate: 50,
        volume: 100,
        pitch: 50,
        appended_silence_ms: 0,
        callback: Some(noop_callback),
        nonblocking: 0,
        user_data: std::ptr::null_mut(),
    }
}

fn c_str(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap()
}

fn new_test_piper_voice() -> *mut DengjenVoice {
    use std::sync::atomic::{AtomicU64, Ordering};

    // Each call gets its own subdirectory: this helper's callers run concurrently under
    // the default test harness, and a shared fixture path races on the file writes below.
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dengjen_capi_user_data_test_{}",
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let model_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../dengjen/models/piper/tests/fixtures/synthetic_piper_batch.onnx");
    assert!(
        model_path.exists(),
        "Model path does not exist: {:?}",
        model_path
    );
    std::fs::copy(&model_path, dir.join("piper_test.onnx")).unwrap();
    let config_path = dir.join("piper_test.onnx.json");
    std::fs::write(
        &config_path,
        r#"{
                "key": null,
                "language": {"code": "en-US"},
                "audio": {"sample_rate": 22050, "quality": null},
                "num_speakers": 1,
                "speaker_id_map": {},
                "streaming": false,
                "espeak": {"voice": "en-us"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "num_symbols": 8,
                "phoneme_map": {},
                "phoneme_id_map": {"^": [1], "$": [2], "_": [3], "t": [4]},
                "phoneme_type": "text",
                "hop_length": 256
            }"#,
    )
    .unwrap();
    let config_cstring = c_str(config_path.to_str().unwrap());
    let mut out_error = ExternError::default();
    // SAFETY: config_path points at a file this function just wrote; config_cstring
    // stays alive (not dropped) for the full duration of this call.
    unsafe {
        libdengjenLoadVoiceFromConfigPath(FfiStr::from_raw(config_cstring.as_ptr()), &mut out_error)
    }
}

#[test]
fn batched_mode_reaches_finished_without_an_error_event() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;

    static SAW_FINISHED: OnceLock<AtomicBool> = OnceLock::new();
    static SAW_ERROR: OnceLock<AtomicBool> = OnceLock::new();
    SAW_FINISHED.get_or_init(|| AtomicBool::new(false));
    SAW_ERROR.get_or_init(|| AtomicBool::new(false));

    extern "C" fn recording_callback(event: SynthesisEvent, _user_data: *mut c_void) -> u8 {
        match event.event_type {
            synth_event::SYNTH_EVENT_FINISHED => {
                SAW_FINISHED.get().unwrap().store(true, Ordering::SeqCst)
            }
            synth_event::SYNTH_EVENT_ERROR => {
                SAW_ERROR.get().unwrap().store(true, Ordering::SeqCst)
            }
            _ => {}
        }
        // SAFETY: test-only reclaim of an event this test's own call produced.
        unsafe { libdengjenFreeSynthesisEvent(event) };
        0
    }

    let voice_ptr = new_test_piper_voice();
    assert!(!voice_ptr.is_null(), "Failed to load test piper voice");
    let mut params = synth_params();
    params.mode = synth_mode::SYNTH_MODE_BATCHED;
    params.callback = Some(recording_callback);
    let mut out_error = ExternError::default();
    let text = c_str("t:_");

    // SAFETY: voice_ptr is a valid handle just loaded above; text stays alive (not
    // dropped) for the full duration of this call.
    unsafe {
        libdengjenSpeak(
            voice_ptr,
            FfiStr::from_raw(text.as_ptr()),
            &params,
            &mut out_error,
        );
        libdengjenUnloadDengjenVoice(voice_ptr);
    }

    assert!(SAW_FINISHED.get().unwrap().load(Ordering::SeqCst));
    assert!(!SAW_ERROR.get().unwrap().load(Ordering::SeqCst));
}

#[test]
fn user_data_round_trips_unchanged_through_every_callback_invocation() {
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use std::sync::OnceLock;

    static LAST_USER_DATA: OnceLock<AtomicPtr<u8>> = OnceLock::new();
    static MISMATCH: OnceLock<AtomicPtr<u8>> = OnceLock::new();
    static SAW_FINISHED: OnceLock<AtomicBool> = OnceLock::new();
    LAST_USER_DATA.get_or_init(|| AtomicPtr::new(std::ptr::null_mut()));
    MISMATCH.get_or_init(|| AtomicPtr::new(std::ptr::null_mut()));
    SAW_FINISHED.get_or_init(|| AtomicBool::new(false));

    extern "C" fn recording_callback(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
        let expected = LAST_USER_DATA.get().unwrap().load(Ordering::SeqCst);
        if user_data as *mut u8 != expected {
            MISMATCH
                .get()
                .unwrap()
                .store(user_data as *mut u8, Ordering::SeqCst);
        }
        if event.event_type == synth_event::SYNTH_EVENT_FINISHED {
            SAW_FINISHED.get().unwrap().store(true, Ordering::SeqCst);
        }
        // SAFETY: test-only reclaim of an event this test's own call produced.
        unsafe { libdengjenFreeSynthesisEvent(event) };
        0
    }

    let mut sentinel: u8 = 0;
    let token: *mut c_void = std::ptr::addr_of_mut!(sentinel).cast();
    LAST_USER_DATA
        .get()
        .unwrap()
        .store(token as *mut u8, Ordering::SeqCst);

    let voice_ptr = new_test_piper_voice();
    assert!(!voice_ptr.is_null(), "Failed to load test piper voice");
    let mut params = synth_params();
    params.callback = Some(recording_callback);
    params.user_data = token;
    let mut out_error = ExternError::default();
    let text = c_str("t:_");

    // SAFETY: voice_ptr is a valid handle just loaded above; text stays alive (not
    // dropped) for the full duration of this call.
    unsafe {
        libdengjenSpeak(
            voice_ptr,
            FfiStr::from_raw(text.as_ptr()),
            &params,
            &mut out_error,
        )
    };
    assert_eq!(out_error.get_code(), ffi_support::ErrorCode::SUCCESS);

    let mismatch = MISMATCH.get().unwrap().load(Ordering::SeqCst);
    assert!(
        mismatch.is_null(),
        "callback received a user_data pointer ({mismatch:?}) that didn't match the one \
             passed into libdengjenSpeak ({token:?})"
    );

    assert!(
        SAW_FINISHED.get().unwrap().load(Ordering::SeqCst),
        "callback never received SYNTH_EVENT_FINISHED; test did not exercise the \
             terminal event path"
    );

    // SAFETY: voice_ptr is a valid handle owned by this test, not used again after this.
    unsafe { libdengjenUnloadDengjenVoice(voice_ptr) };
}

#[test]
fn get_audio_info_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();
    let mut audio_info = AudioInfo {
        sample_rate: 0,
        num_channels: 0,
        sample_width: 0,
    };

    // SAFETY: a null `voice_ptr` is explicitly covered by `libdengjenGetAudioInfo`'s own
    // `# Safety` doc -- it's handled gracefully (writes a NULL_POINTER error) rather than
    // dereferenced.
    unsafe {
        libdengjenGetAudioInfo(std::ptr::null_mut(), &mut audio_info, &mut out_error);
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: `out_error`'s message is never freed by `Drop` per ffi_support's documented
    // contract (real FFI consumers free it via `libdengjenFreeString`); release it here so
    // the test doesn't leak.
    unsafe { out_error.manually_release() };
}

#[test]
fn get_piper_default_synth_config_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();

    // SAFETY: a null `voice_ptr` is explicitly covered by `libdengjenGetPiperDefaultSynthConfig`'s
    // own `# Safety` doc -- it's handled gracefully (writes a NULL_POINTER error) rather than
    // dereferenced.
    let result =
        unsafe { libdengjenGetPiperDefaultSynthConfig(std::ptr::null_mut(), &mut out_error) };
    assert!(result.is_null());
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn set_piper_synth_config_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();
    let synth_config = PiperSynthConfig {
        speaker: 0,
        length_scale: 1.0,
        noise_scale: 1.0,
        noise_w: 1.0,
    };

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`
    // -- same null-`voice_ptr`-handled-gracefully contract, on `libdengjenSetPiperSynthConfig`.
    unsafe {
        libdengjenSetPiperSynthConfig(std::ptr::null_mut(), synth_config, &mut out_error);
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn set_synthesis_parameter_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();
    let key = FfiStr::from_cstr(c"noise_scale");

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`
    // -- same null-`voice_ptr`-handled-gracefully contract, on `libdengjenSetSynthesisParameter`.
    unsafe {
        libdengjenSetSynthesisParameter(std::ptr::null_mut(), key, 0.5, &mut out_error);
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn load_voice_errors_on_a_missing_config_path() {
    let path = std::path::Path::new("/nonexistent-dengjen-capi-load-voice-test.json");
    assert!(load_voice(path).is_err());
}

fn write_temp_config(dir: &std::path::Path, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn load_voice_routes_kokoro_model_type_toward_the_kokoro_loader() {
    let dir = std::env::temp_dir().join("dengjen_capi_load_voice_test_kokoro");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "kokoro"}"#);
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete Kokoro config"),
    };
    assert!(
        err.contains("model_path"),
        "expected a Kokoro-loader error naming the missing `model_path` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_routes_melotts_model_type_toward_the_melotts_loader() {
    let dir = std::env::temp_dir().join("dengjen_capi_load_voice_test_melotts");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(
        &dir,
        "config.json",
        r#"{"model_type": "melotts", "audio": {"sample_rate": 24000}}"#,
    );
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete MeloTTS config"),
    };
    assert!(
        err.contains("phonemizer"),
        "expected a MeloTTS-loader error naming the missing `phonemizer` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_routes_vits_model_type_toward_the_piper_loader() {
    let dir = std::env::temp_dir().join("dengjen_capi_load_voice_test_vits");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "vits"}"#);
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete VITS config"),
    };
    assert!(
        err.contains("audio"),
        "expected a Piper-loader error naming the missing `audio` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

struct FakeModel {
    fallback_config: Mutex<Option<dengjen_tts_core::SynthesisConfig>>,
}

impl DengjenModel for FakeModel {
    fn audio_output_info(&self) -> DengjenResult<dengjen_tts_core::AudioInfo> {
        Ok(dengjen_tts_core::AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<dengjen_tts_core::Phonemes> {
        Ok(dengjen_tts_core::Phonemes::from(Vec::<String>::new()))
    }
    fn speak_batch(
        &self,
        _phoneme_batches: Vec<String>,
    ) -> DengjenResult<Vec<dengjen_tts_core::Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> dengjen_tts_core::DengjenAudioResult {
        Ok(dengjen_tts_core::Audio::new(
            AudioSamples::from(Vec::new()),
            16000,
            None,
        ))
    }
    fn get_default_synthesis_config(
        &self,
    ) -> DengjenResult<Option<dengjen_tts_core::SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(
        &self,
    ) -> DengjenResult<Option<dengjen_tts_core::SynthesisConfig>> {
        Ok(self.fallback_config.lock().unwrap().clone())
    }
    fn set_fallback_synthesis_config(
        &self,
        synthesis_config: &dengjen_tts_core::SynthesisConfig,
    ) -> DengjenResult<()> {
        *self.fallback_config.lock().unwrap() = Some(synthesis_config.clone());
        Ok(())
    }
}

fn fake_voice() -> DengjenVoice {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(FakeModel {
        fallback_config: Mutex::new(None),
    });
    DengjenVoice::from(DengjenSpeechSynthesizer::new(model).unwrap())
}

#[test]
fn set_synthesis_parameter_null_key_returns_invalid_utf8_error_without_panicking() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();

    // SAFETY: constructing a null `FfiStr` is the whole point of this test — no C caller is
    // dereferencing it, `libdengjenSetSynthesisParameter` must reject it gracefully instead.
    let null_key = unsafe { FfiStr::from_raw(std::ptr::null()) };

    // SAFETY: `voice` is a valid handle owned by this test; `null_key` is deliberately
    // invalid, which `libdengjenSetSynthesisParameter`'s own `# Safety` doc covers by
    // rejecting it (`INVALID_UTF8_SEQUENCE`) instead of dereferencing it.
    unsafe {
        libdengjenSetSynthesisParameter(&mut voice, null_key, 0.5, &mut out_error);
    }
    assert_eq!(
        out_error.get_code().code(),
        error_codes::INVALID_UTF8_SEQUENCE
    );

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

const NOT_UTF8: &std::ffi::CStr = c"\xff\xfe";

fn code_of(out_error: ExternError) -> i32 {
    let code = out_error.get_code().code();
    // SAFETY: any message was allocated by `call_with_result` and is released once.
    unsafe { out_error.manually_release() };
    code
}

fn empty_temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dengjen_capi_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn speak_rejects_text_that_is_not_utf8() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let text = FfiStr::from_cstr(NOT_UTF8);

    // SAFETY: `voice` and the NUL-terminated `text` are valid for the whole call.
    unsafe { libdengjenSpeak(&mut voice, text, &synth_params(), &mut out_error) };

    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
}

#[test]
fn speak_to_file_rejects_text_that_is_not_utf8() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let dir = empty_temp_dir("utf8_text");
    let file = c_str(dir.join("out.wav").to_str().unwrap());

    // SAFETY: `voice` and both NUL-terminated strings are valid for the whole call.
    unsafe {
        libdengjenSpeakToFile(
            &mut voice,
            FfiStr::from_cstr(NOT_UTF8),
            &synth_params(),
            FfiStr::from_cstr(&file),
            &mut out_error,
        )
    };

    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn speak_to_file_rejects_a_file_name_that_is_not_utf8() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let dir = empty_temp_dir("utf8_name");
    let mut name = format!("{}/", dir.to_str().unwrap()).into_bytes();
    name.extend_from_slice(NOT_UTF8.to_bytes());
    let file = std::ffi::CString::new(name).unwrap();

    // SAFETY: `voice` and both NUL-terminated strings are valid for the whole call.
    unsafe {
        libdengjenSpeakToFile(
            &mut voice,
            FfiStr::from_cstr(c"hello"),
            &synth_params(),
            FfiStr::from_cstr(&file),
            &mut out_error,
        )
    };

    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn set_synthesis_parameter_rejects_a_key_that_is_not_utf8() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let key = FfiStr::from_cstr(NOT_UTF8);

    // SAFETY: `voice` and the NUL-terminated `key` are valid for the whole call.
    unsafe { libdengjenSetSynthesisParameter(&mut voice, key, 0.5, &mut out_error) };

    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
}

#[test]
fn get_synthesis_parameter_rejects_a_key_that_is_not_utf8() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let mut value = 0.0_f32;
    let key = FfiStr::from_cstr(NOT_UTF8);

    // SAFETY: `voice`, `value` and the NUL-terminated `key` are valid for the whole call.
    unsafe { libdengjenGetSynthesisParameter(&mut voice, key, &mut value, &mut out_error) };

    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
}

#[test]
fn load_voice_rejects_a_config_path_that_is_not_utf8() {
    let mut out_error = ExternError::default();
    let path = FfiStr::from_cstr(NOT_UTF8);

    // SAFETY: the NUL-terminated `path` and `out_error` are valid for the whole call.
    let voice = unsafe { libdengjenLoadVoiceFromConfigPath(path, &mut out_error) };

    assert!(voice.is_null());
    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
}

#[cfg(feature = "ort-dylib")]
#[test]
fn set_ort_dylib_path_rejects_a_path_that_is_not_utf8() {
    let mut out_error = ExternError::default();
    let path = FfiStr::from_cstr(NOT_UTF8);

    // SAFETY: the NUL-terminated `path` and `out_error` are valid for the whole call.
    unsafe { libdengjenSetOrtDylibPath(path, &mut out_error) };

    assert_eq!(code_of(out_error), error_codes::INVALID_UTF8_SEQUENCE);
}

#[cfg(feature = "ort-dylib")]
#[test]
fn set_ort_dylib_path_reports_a_null_path_as_a_null_pointer() {
    let mut out_error = ExternError::default();
    // SAFETY: a null path is the case under test.
    let path = unsafe { FfiStr::from_raw(std::ptr::null()) };

    // SAFETY: `out_error` is valid; the null `path` is rejected, not dereferenced.
    unsafe { libdengjenSetOrtDylibPath(path, &mut out_error) };

    assert_eq!(code_of(out_error), error_codes::NULL_POINTER);
}

#[test]
fn get_synthesis_parameter_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();
    let key = FfiStr::from_cstr(c"custom_knob");
    let mut value: f32 = 0.0;

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`
    // -- same null-`voice_ptr`-handled-gracefully contract, on `libdengjenGetSynthesisParameter`.
    let found = unsafe {
        libdengjenGetSynthesisParameter(std::ptr::null_mut(), key, &mut value, &mut out_error)
    };
    assert!(!found);
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn get_synthesis_parameter_returns_false_for_a_key_that_was_never_set() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let key = FfiStr::from_cstr(c"custom_knob");
    let mut value: f32 = 0.0;

    // SAFETY: `voice`/`value` are well-aligned pointers to a live `DengjenVoice`/`f32`, and
    // `key` is a valid NUL-terminated C string for the call's duration -- satisfies
    // `libdengjenGetSynthesisParameter`'s own `# Safety` doc.
    let found =
        unsafe { libdengjenGetSynthesisParameter(&mut voice, key, &mut value, &mut out_error) };
    assert!(!found);
    assert!(out_error.get_code().is_success());
}

#[test]
fn get_synthesis_parameter_round_trips_a_value_set_via_set_synthesis_parameter() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let key = FfiStr::from_cstr(c"custom_knob");

    // SAFETY: `voice` is a valid handle owned by this test, and `key` is valid for the
    // duration of this call.
    unsafe {
        libdengjenSetSynthesisParameter(&mut voice, key, 1.25, &mut out_error);
    }
    assert!(out_error.get_code().is_success());

    let mut value: f32 = 0.0;
    let key2 = FfiStr::from_cstr(c"custom_knob");

    // SAFETY: see above -- same valid `voice` handle, `key2` valid for the duration of
    // this call.
    let found =
        unsafe { libdengjenGetSynthesisParameter(&mut voice, key2, &mut value, &mut out_error) };
    assert!(found);
    assert!(out_error.get_code().is_success());
    assert_eq!(value, 1.25);
}

#[test]
fn speak_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`
    // -- same null-`voice_ptr`-handled-gracefully contract, on `libdengjenSpeak`.
    unsafe {
        libdengjenSpeak(
            std::ptr::null_mut(),
            FfiStr::from_cstr(&text),
            &synth_params(),
            &mut out_error,
        );
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn speak_null_params_returns_null_pointer_error_without_panicking() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();

    // SAFETY: `voice` is a valid handle owned by this test; a null `params` is handled.
    unsafe {
        libdengjenSpeak(
            &mut voice,
            FfiStr::from_cstr(&text),
            std::ptr::null(),
            &mut out_error,
        );
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: the message was allocated by `call_with_result` and is released once.
    unsafe { out_error.manually_release() };
}

#[test]
fn speak_rejects_a_params_struct_smaller_than_the_first_layout() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();
    let mut params = synth_params();
    params.struct_size = SYNTHESIS_PARAMS_V1_SIZE - 1;

    // SAFETY: `voice` is a valid handle owned by this test and `params` is a full struct.
    unsafe {
        libdengjenSpeak(
            &mut voice,
            FfiStr::from_cstr(&text),
            &params,
            &mut out_error,
        );
    }
    assert_eq!(
        out_error.get_code().code(),
        error_codes::INVALID_CONFIGURATION
    );

    // SAFETY: the message was allocated by `call_with_result` and is released once.
    unsafe { out_error.manually_release() };
}

#[repr(C)]
struct NewerSynthesisParams {
    known: SynthesisParams,
    appended: [u8; 64],
}

extern "C" fn flag_finished_callback(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    if event.event_type == synth_event::SYNTH_EVENT_FINISHED {
        // SAFETY: `user_data` is the `AtomicBool` of the test that passed this callback.
        unsafe { &*user_data.cast::<AtomicBool>() }.store(true, Ordering::SeqCst);
    }
    // SAFETY: the event came from the synthesis call and is freed once.
    unsafe { libdengjenFreeSynthesisEvent(event) };
    0
}

#[test]
fn speak_accepts_a_params_struct_larger_than_the_current_layout() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();
    let finished = AtomicBool::new(false);
    let mut newer = NewerSynthesisParams {
        known: synth_params(),
        appended: [0xff; 64],
    };
    newer.known.struct_size = std::mem::size_of::<NewerSynthesisParams>() as u32;
    newer.known.callback = Some(flag_finished_callback);
    newer.known.user_data = std::ptr::addr_of!(finished).cast_mut().cast();

    // SAFETY: `voice` is a valid handle, and `newer` is readable for the `struct_size` it
    // declares; `finished` outlives this blocking call.
    unsafe {
        libdengjenSpeak(
            &mut voice,
            FfiStr::from_cstr(&text),
            std::ptr::addr_of!(newer).cast(),
            &mut out_error,
        );
    }
    assert!(out_error.get_code().is_success());
    assert!(finished.load(Ordering::SeqCst));
}

#[test]
fn abi_version_matches_the_exported_constant() {
    assert_eq!(libdengjenAbiVersion(), DENGJEN_ABI_VERSION);
}

#[test]
fn speak_null_callback_returns_null_pointer_error_without_panicking() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();
    let mut params = synth_params();
    params.callback = None;

    // SAFETY: `voice` is a valid handle owned by this test; a null `params.callback` is
    // explicitly covered by `libdengjenSpeak`'s own `# Safety` doc -- handled the same way
    // as a null `voice_ptr` (a NULL_POINTER error written to `out_error`).
    unsafe {
        libdengjenSpeak(
            &mut voice,
            FfiStr::from_cstr(&text),
            &params,
            &mut out_error,
        );
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn speak_to_file_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();
    let filename = std::ffi::CString::new("out.wav").unwrap();

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`
    // -- same null-`voice_ptr`-handled-gracefully contract, on `libdengjenSpeakToFile`.
    let result = unsafe {
        libdengjenSpeakToFile(
            std::ptr::null_mut(),
            FfiStr::from_cstr(&text),
            &synth_params(),
            FfiStr::from_cstr(&filename),
            &mut out_error,
        )
    };
    assert_eq!(result, 0);
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn speak_to_file_write_failure_populates_out_error_instead_of_reporting_success() {
    let mut voice = fake_voice();
    let mut out_error = ExternError::default();
    let text = std::ffi::CString::new("hello").unwrap();
    let filename =
        std::ffi::CString::new("/nonexistent-dengjen-capi-test-dir-xyz/out.wav").unwrap();

    // SAFETY: `voice` is a valid handle owned by this test.
    let result = unsafe {
        libdengjenSpeakToFile(
            &mut voice,
            FfiStr::from_cstr(&text),
            &synth_params(),
            FfiStr::from_cstr(&filename),
            &mut out_error,
        )
    };
    assert_eq!(result, 0);
    assert!(!out_error.get_code().is_success());

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn cancel_null_voice_returns_null_pointer_error_without_panicking() {
    let mut out_error = ExternError::default();

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`
    // -- same null-`voice_ptr`-handled-gracefully contract, on `libdengjenCancel`.
    unsafe {
        libdengjenCancel(std::ptr::null_mut(), &mut out_error);
    }
    assert_eq!(out_error.get_code().code(), error_codes::NULL_POINTER);

    // SAFETY: see `get_audio_info_null_voice_returns_null_pointer_error_without_panicking`.
    unsafe { out_error.manually_release() };
}

#[test]
fn cancel_cancels_the_token_held_in_the_slot() {
    let token = CancellationToken::new();
    let slot = Arc::new(Mutex::new(Some(token.clone())));

    assert!(_cancel(&slot).is_ok());

    assert!(token.is_cancelled());
}

#[test]
fn cancel_on_an_empty_slot_is_a_noop() {
    let slot: Arc<Mutex<Option<CancellationToken>>> = Arc::new(Mutex::new(None));

    assert!(_cancel(&slot).is_ok());

    assert!(slot.lock().unwrap().is_none());
}

#[test]
fn cancel_slot_guard_clears_the_slot_when_it_still_holds_its_own_token() {
    let slot = Arc::new(Mutex::new(None));
    let token = CancellationToken::new();
    *slot.lock().unwrap() = Some(token.clone());

    drop(CancelSlotGuard {
        slot: Arc::clone(&slot),
        token,
    });

    assert!(slot.lock().unwrap().is_none());
}

#[test]
fn cancel_slot_guard_does_not_clobber_a_different_tokens_slot() {
    let slot = Arc::new(Mutex::new(None));
    let token_a = CancellationToken::new();
    let token_b = CancellationToken::new();
    *slot.lock().unwrap() = Some(token_a.clone());
    let guard_a = CancelSlotGuard {
        slot: Arc::clone(&slot),
        token: token_a,
    };

    *slot.lock().unwrap() = Some(token_b.clone());
    drop(guard_a);

    let held = slot.lock().unwrap();
    assert!(held.as_ref().unwrap().points_to_same_flag(&token_b));
}

#[test]
fn error_codes_round_trip_through_dengjen_ffi_error() {
    let cases = [
        (
            DengjenError::FailedToLoadResource("x".into()),
            error_codes::FAILED_TO_LOAD_RESOURCE,
        ),
        (
            DengjenError::PhonemizationError("x".into()),
            error_codes::PHONEMIZATION_ERROR,
        ),
        (
            DengjenError::InferenceError("x".into()),
            error_codes::INFERENCE_ERROR,
        ),
        (
            DengjenError::InvalidConfiguration("x".into()),
            error_codes::INVALID_CONFIGURATION,
        ),
        (
            DengjenError::UnsupportedOperation("x".into()),
            error_codes::UNSUPPORTED_OPERATION,
        ),
        (
            DengjenError::OperationError("x".into()),
            error_codes::OPERATION_ERROR,
        ),
    ];
    for (err, expected_code) in cases {
        let ffi_err: DengjenFFIError = err.into();
        assert_eq!(ffi_err.0, expected_code);
    }
}

#[test]
fn an_error_message_names_its_cause_once() {
    for message in ["cannot read `a`", "cannot read `a`: denied"] {
        let error = DengjenError::FailedToLoadResource(message.into())
            .with_source(std::io::Error::other("denied"));
        let ffi_err: DengjenFFIError = error.into();
        assert_eq!(ffi_err.1, "cannot read `a`: denied");
    }
}
