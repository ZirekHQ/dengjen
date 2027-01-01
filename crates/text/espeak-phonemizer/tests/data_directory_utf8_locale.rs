#![cfg(windows)]

mod common;

use common::copy_tree;
use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::ffi::{c_char, c_int};
use std::path::{Path, PathBuf};
use std::{env, fs, process};
use windows_sys::Win32::Globalization::GetACP;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const WESTERN_CODE_PAGE: u32 = 1252;
const LC_ALL: c_int = 0;

extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
}

fn use_utf8_locale() {
    // SAFETY: the name is NUL-terminated, and this process runs no other test.
    let locale = unsafe { setlocale(LC_ALL, c".UTF-8".as_ptr()) };
    assert!(!locale.is_null(), "the C runtime has no UTF-8 locale");
}

fn copy_data(data: &Path, directory: &Path) {
    copy_tree(
        &data.join("espeak-ng-data"),
        &directory.join("espeak-ng-data"),
    );
}

/// The bytes of `Ãª` in the Western code page are `ê` in UTF-8, the name of the decoy.
#[test]
fn a_utf8_locale_never_selects_the_directory_that_the_bytes_name_in_utf8() {
    // SAFETY: `GetACP` takes no arguments and only returns a number.
    if unsafe { GetACP() } != WESTERN_CODE_PAGE {
        println!("skipped: the system code page is not {WESTERN_CODE_PAGE}");
        return;
    }
    let Some(data) = env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY).map(PathBuf::from) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let root = env::temp_dir().join(format!("dengjen-locale-{}", process::id()));
    let real = root.join("DengÃª");
    copy_data(&data, &real);
    copy_data(&data, &root.join("Dengê"));
    use_utf8_locale();
    assert!(set_data_directory(real.clone()));

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&root).expect("temporary directory removal");
    let message = outcome.expect_err("eSpeak NG accepted a path that names two directories");
    let refusal = format!(
        "the path `{}` has characters that a UTF-8 C runtime locale reads differently",
        real.display()
    );
    assert!(
        message.to_string().contains(&refusal),
        "unexpected error: {message}"
    );
}
