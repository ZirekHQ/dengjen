#![cfg(windows)]

mod common;

use common::copy_tree;
use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::fs;
use std::path::PathBuf;
use windows_sys::Win32::Globalization::GetACP;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const WESTERN_CODE_PAGE: u32 = 1252;

/// The Western ANSI code page has no `ē`; Windows replaces it by `e`, the name of the decoy.
#[test]
fn a_directory_outside_the_code_page_never_selects_a_similar_name() {
    // SAFETY: `GetACP` takes no arguments and only returns a number.
    if unsafe { GetACP() } != WESTERN_CODE_PAGE {
        println!("skipped: the system code page is not {WESTERN_CODE_PAGE}");
        return;
    }
    let Some(data) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let root = std::env::temp_dir().join(format!("dengjen-outside-{}", std::process::id()));
    let (real, decoy) = (root.join("Dengē"), root.join("Denge"));
    copy_tree(
        &PathBuf::from(data).join("espeak-ng-data"),
        &decoy.join("espeak-ng-data"),
    );
    fs::create_dir_all(real.join("espeak-ng-data")).expect("real directory");
    assert!(set_data_directory(real.clone()));

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&root).expect("temporary directory removal");
    let message = outcome.expect_err("eSpeak data was loaded from the decoy directory");
    let refusal = format!(
        "Failed to initialize eSpeak-ng: the path `{}` has characters outside the system code page",
        real.display()
    );
    assert!(
        message.to_string().contains(&refusal),
        "unexpected error: {message}"
    );
}
