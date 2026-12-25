//! `libdengjenSetOrtDylibPath` is set once; runtime initialisation failure is permanent
//! Needs `--features ort-dylib`. The paths are fake and never point at a real library.
#![cfg(feature = "ort-dylib")]
use ffi_support::{ExternError, FfiStr};
use libdengjen::{libdengjenLoadVoiceFromConfigPath, libdengjenSetOrtDylibPath};

fn set(path: *const std::ffi::c_char) -> (i32, String) {
    let mut error = ExternError::default();
    // SAFETY: `path` is null, invalid UTF-8 or NUL-terminated, as each case intends.
    unsafe { libdengjenSetOrtDylibPath(FfiStr::from_raw(path), &mut error) };
    let message = error.get_message().as_opt_str().unwrap_or("").to_owned();
    let code = error.get_code().code();
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    (code, message)
}

fn load() -> (i32, String) {
    let mut error = ExternError::default();
    // SAFETY: valid NUL-terminated path.
    let voice = unsafe {
        libdengjenLoadVoiceFromConfigPath(
            FfiStr::from_raw(c"/nonexistent/v.json".as_ptr()),
            &mut error,
        )
    };
    assert!(voice.is_null());
    let message = error.get_message().as_opt_str().unwrap_or("").to_owned();
    let code = error.get_code().code();
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    (code, message)
}

#[test]
fn rule180_path_is_set_once_and_a_failed_initialisation_is_permanent() {
    assert_eq!(set(std::ptr::null()).0, 22);
    assert_eq!(set([0xff_u8, 0].as_ptr().cast()).0, 20);

    let first = c"/nonexistent/fake/libonnxruntime_a.so";
    assert_eq!(set(first.as_ptr()), (0, String::new()));
    assert_eq!(
        set(first.as_ptr()),
        (0, String::new()),
        "the same path again is accepted"
    );
    let (code, message) = set(c"/nonexistent/fake/libonnxruntime_b.so".as_ptr());
    assert_eq!(code, 19);
    assert_eq!(
        message,
        "the onnxruntime path is already set to `/nonexistent/fake/libonnxruntime_a.so`"
    );

    let (code, message) = load();
    assert_eq!(code, 19);
    assert!(
        message.contains("Failed to load onnxruntime from `/nonexistent/fake/libonnxruntime_a.so`"),
        "{message}"
    );
    assert_eq!(
        load(),
        (code, message),
        "initialisation failure is permanent and repeats"
    );
    assert_eq!(
        set(first.as_ptr()).0,
        0,
        "an unchanged path is still accepted after init"
    );
}
