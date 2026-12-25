//! A path set after the runtime was initialised is rejected. Needs `--features
//! ort-dylib`.
#![cfg(feature = "ort-dylib")]
use ffi_support::{ExternError, FfiStr};
use libdengjen::{libdengjenLoadVoiceFromConfigPath, libdengjenSetOrtDylibPath};

#[test]
fn rule180_setting_the_path_after_initialisation_is_an_operation_error() {
    let mut error = ExternError::default();
    // SAFETY: valid NUL-terminated path; the load attempt initialises (or fails to initialise)
    // the runtime either way.
    let voice = unsafe {
        libdengjenLoadVoiceFromConfigPath(
            FfiStr::from_raw(c"/nonexistent/v.json".as_ptr()),
            &mut error,
        )
    };
    assert!(voice.is_null());
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };

    let mut error = ExternError::default();
    // SAFETY: valid NUL-terminated path.
    unsafe {
        libdengjenSetOrtDylibPath(
            FfiStr::from_raw(c"/nonexistent/fake/libonnxruntime.so".as_ptr()),
            &mut error,
        )
    };
    assert_eq!(error.get_code().code(), 19);
    assert_eq!(
        error.get_message().as_opt_str(),
        Some("onnxruntime is already initialized; set its path before loading a voice")
    );
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
}
