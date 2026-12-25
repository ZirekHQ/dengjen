//! Log callback registration: once per process, argument validation, delivery, re-entry guard
//! One test per process because registration is permanent.
use ffi_support::{ExternError, FfiStr};
use libdengjen::{
    error_codes, libdengjenLoadVoiceFromConfigPath, libdengjenSetLogCallback, DengjenLogCallback,
    DENGJEN_LOG_ERROR,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::Mutex;

type Records = Mutex<Vec<(i32, String, String)>>;

static RECORDS: Records = Mutex::new(Vec::new());

extern "C" fn record(
    level: i32,
    target: *const c_char,
    message: *const c_char,
    user_data: *mut c_void,
) {
    // SAFETY: `register` passes `RECORDS` as `user_data`.
    let records = unsafe { &*user_data.cast::<Records>() };
    // SAFETY: the library passes NUL-terminated strings that outlive this call.
    let (target, message) = unsafe { (CStr::from_ptr(target), CStr::from_ptr(message)) };
    records.lock().unwrap().push((
        level,
        target.to_string_lossy().into_owned(),
        message.to_string_lossy().into_owned(),
    ));
    tracing::error!("from the callback");
    tracing::error!("from the callback again");
}

fn register(callback: DengjenLogCallback, max_level: i32) -> i32 {
    let mut error = ExternError::success();
    let user_data = std::ptr::from_ref(&RECORDS).cast_mut().cast();
    // SAFETY: `error` is a live slot, and `RECORDS` lives until the process exits.
    unsafe { libdengjenSetLogCallback(callback, user_data, max_level, &mut error) };
    let code = error.get_code().code();
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    code
}

fn load_invalid_voice() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("voice.onnx.json");
    std::fs::write(&config, "{}").unwrap();
    let path = CString::new(config.to_str().unwrap()).unwrap();
    let mut error = ExternError::success();
    // SAFETY: `path` is NUL-terminated and `error` is a live slot.
    let voice =
        unsafe { libdengjenLoadVoiceFromConfigPath(FfiStr::from_raw(path.as_ptr()), &mut error) };
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    assert!(voice.is_null());
}

#[test]
fn rule208_registers_once_validates_arguments_and_delivers_library_errors() {
    assert_eq!(register(None, DENGJEN_LOG_ERROR), error_codes::NULL_POINTER);
    assert_eq!(
        register(Some(record), 0),
        error_codes::INVALID_CONFIGURATION
    );
    assert_eq!(
        register(Some(record), 6),
        error_codes::INVALID_CONFIGURATION
    );
    assert_eq!(
        register(Some(record), -1),
        error_codes::INVALID_CONFIGURATION
    );
    assert_eq!(register(Some(record), DENGJEN_LOG_ERROR), 0);
    assert_eq!(
        register(Some(record), DENGJEN_LOG_ERROR),
        error_codes::OPERATION_ERROR
    );

    load_invalid_voice();
    std::thread::spawn(|| tracing::error!("from another thread"))
        .join()
        .unwrap();
    std::thread::spawn(|| tracing::warn!("below the maximum level"))
        .join()
        .unwrap();

    let records = RECORDS.lock().unwrap();
    assert!(records.iter().any(|(level, target, message)| {
        *level == DENGJEN_LOG_ERROR
            && target.starts_with("dengjen_tts_piper")
            && message.contains("in from_config_path{config_path=")
    }));
    // Events raised on the callback's own thread while it runs are dropped.
    assert!(!records.iter().any(|r| r.2.contains("from the callback")));
    assert!(records
        .iter()
        .any(|r| !r.1.is_empty() && r.2 == "from another thread"));
    assert!(!records.iter().any(|r| r.2 == "below the maximum level"));
}
