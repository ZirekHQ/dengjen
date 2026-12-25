//! Registration fails when the host already owns the tracing subscriber.
use ffi_support::ExternError;
use libdengjen::{error_codes, libdengjenSetLogCallback, DENGJEN_LOG_ERROR};
use std::ffi::{c_char, c_void};

extern "C" fn ignore(_: i32, _: *const c_char, _: *const c_char, _: *mut c_void) {}

#[test]
fn rule208_rejects_registration_when_the_host_owns_the_subscriber() {
    tracing::subscriber::set_global_default(tracing_subscriber::Registry::default()).unwrap();
    let mut error = ExternError::success();
    // SAFETY: `error` is a live slot and `ignore` never reads `user_data`.
    unsafe {
        libdengjenSetLogCallback(
            Some(ignore),
            std::ptr::null_mut(),
            DENGJEN_LOG_ERROR,
            &mut error,
        )
    };
    let code = error.get_code().code();
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    assert_eq!(code, error_codes::OPERATION_ERROR);
}
