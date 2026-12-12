//! eSpeak-ng must leave the process locale at "C". On Windows the first `setlocale` that leaves
//! it moves every later C runtime call in the process, onnxruntime's model loading included,
//! onto a slower path that restoring "C" does not undo.
#![cfg(windows)]

use dengjen_espeak_phonemizer::{test_may_skip_without_data, text_to_phonemes};
use std::ffi::{c_char, c_int, CStr};

const LC_CTYPE: c_int = 2;

extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *const c_char;
}

fn ctype_locale() -> String {
    // SAFETY: a null `locale` only queries the current locale; the returned pointer is a
    // NUL-terminated string the C runtime owns, and it is copied before the next call.
    unsafe { CStr::from_ptr(setlocale(LC_CTYPE, std::ptr::null())) }
        .to_string_lossy()
        .into_owned()
}

#[test]
fn phonemizing_leaves_the_process_locale_unchanged() {
    let before = ctype_locale();
    match text_to_phonemes("caf\u{e9}", "fr", None, true, false) {
        Ok(phonemes) => assert_eq!(phonemes, ["kaf\u{2c8}e."]),
        Err(error) if test_may_skip_without_data(&error.to_string()) => return,
        Err(error) => panic!("phonemizing failed: {error}"),
    }
    assert_eq!(before, "C");
    assert_eq!(ctype_locale(), before);
}
