//! Log levels, target, fields, spans and NUL replacement. Own process: registration is
//! permanent.
use ffi_support::ExternError;
use libdengjen::{
    libdengjenSetLogCallback, DENGJEN_LOG_DEBUG, DENGJEN_LOG_ERROR, DENGJEN_LOG_INFO,
    DENGJEN_LOG_TRACE, DENGJEN_LOG_WARN,
};
use std::ffi::{c_char, c_void, CStr};
use std::sync::Mutex;

static RECORDS: Mutex<Vec<(i32, String, String)>> = Mutex::new(Vec::new());

extern "C" fn record(
    level: i32,
    target: *const c_char,
    message: *const c_char,
    _user_data: *mut c_void,
) {
    // SAFETY: the library passes NUL-terminated strings that outlive this call.
    let (target, message) = unsafe { (CStr::from_ptr(target), CStr::from_ptr(message)) };
    RECORDS.lock().unwrap().push((
        level,
        target.to_string_lossy().into_owned(),
        message.to_string_lossy().into_owned(),
    ));
}

#[test]
fn rule208_level_codes_threshold_fields_spans_and_nul_replacement() {
    assert_eq!(
        (
            DENGJEN_LOG_ERROR,
            DENGJEN_LOG_WARN,
            DENGJEN_LOG_INFO,
            DENGJEN_LOG_DEBUG,
            DENGJEN_LOG_TRACE
        ),
        (1, 2, 3, 4, 5)
    );
    let mut error = ExternError::success();
    // SAFETY: `error` is a live slot; `record` ignores `user_data`.
    unsafe {
        libdengjenSetLogCallback(
            Some(record),
            std::ptr::null_mut(),
            DENGJEN_LOG_DEBUG,
            &mut error,
        )
    };
    assert_eq!(error.get_code().code(), 0);
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };

    let target = "dengjen_levels_test";
    tracing::error!(target: "dengjen_levels_test", "e");
    tracing::warn!(target: "dengjen_levels_test", "w");
    tracing::info!(target: "dengjen_levels_test", "i");
    tracing::debug!(target: "dengjen_levels_test", "d");
    tracing::trace!(target: "dengjen_levels_test", "t");
    tracing::info!(target: "dengjen_levels_test", key = 5, "with field");
    tracing::info!(target: "dengjen_levels_test", "nul\0inside");
    {
        let _span = tracing::info_span!("work", id = 7).entered();
        tracing::info!(target: "dengjen_levels_test", "inner");
    }

    let records: Vec<_> = RECORDS
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.1 == target)
        .cloned()
        .collect();
    let simple: Vec<(i32, &str)> = records
        .iter()
        .take(4)
        .map(|r| (r.0, r.2.as_str()))
        .collect();
    assert_eq!(simple, vec![(1, "e"), (2, "w"), (3, "i"), (4, "d")]);
    assert_eq!(
        records[4],
        (3, target.to_string(), "with field key=5".to_string())
    );
    assert_eq!(
        records[5],
        (3, target.to_string(), "nul\u{fffd}inside".to_string())
    );
    assert_eq!(
        records[6],
        (3, target.to_string(), "inner in work{id=7}".to_string())
    );
    assert_eq!(
        records.len(),
        7,
        "TRACE is above the DEBUG maximum and must not arrive"
    );
}
