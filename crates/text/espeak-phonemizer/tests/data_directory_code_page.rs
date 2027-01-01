#![cfg(windows)]

mod common;

use common::copy_tree;
use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::fs;
use std::path::PathBuf;
use windows_sys::Win32::Globalization::{GetACP, CP_UTF8};

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const WESTERN_CODE_PAGE: u32 = 1252;
const TURKISH_CODE_PAGE: u32 = 1254;

/// `ê` is in the Western and Turkish ANSI code pages and in UTF-8.
#[test]
fn a_directory_with_a_character_of_the_code_page_is_used() {
    // SAFETY: `GetACP` takes no arguments and only returns a number.
    let page = unsafe { GetACP() };
    if !matches!(page, WESTERN_CODE_PAGE | TURKISH_CODE_PAGE | CP_UTF8) {
        println!("skipped: the system code page {page} may have no `ê`");
        return;
    }
    let Some(data) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let temporary = std::env::temp_dir();
    if !temporary.as_os_str().is_ascii() {
        println!("skipped: the code page may not hold the temporary directory {temporary:?}");
        return;
    }
    let root = temporary.join(format!("dengjen-page-{}", std::process::id()));
    let directory = root.join("Dengê");
    copy_tree(
        &PathBuf::from(data).join("espeak-ng-data"),
        &directory.join("espeak-ng-data"),
    );
    assert!(set_data_directory(directory));

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&root).expect("temporary directory removal");
    assert_eq!(outcome.expect("phonemes").join(""), "tˈɛst.");
}
