#![cfg(windows)]

mod common;

use common::copy_tree;
use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::fs;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Globalization::GetACP;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const WESTERN_CODE_PAGE: u32 = 1252;

/// The phoneme table alone passes the check that runs before eSpeak NG starts, so only eSpeak NG
/// itself can fail.
fn copy_phoneme_table(data: &Path, directory: &Path) {
    let target = directory.join("espeak-ng-data");
    fs::create_dir_all(&target).expect("real directory");
    fs::copy(data.join("espeak-ng-data/phontab"), target.join("phontab")).expect("phoneme table");
}

/// `Dengê` in UTF-8 reads as `DengÃª` in the Western ANSI code page, which another account
/// could create beside the real directory.
#[test]
fn a_non_ascii_directory_never_reads_the_directory_its_bytes_name() {
    // SAFETY: `GetACP` takes no arguments and only returns a number.
    if unsafe { GetACP() } != WESTERN_CODE_PAGE {
        println!("skipped: the system code page is not {WESTERN_CODE_PAGE}");
        return;
    }
    let Some(data) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY).map(PathBuf::from) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let root = std::env::temp_dir().join(format!("dengjen-ansi-{}", std::process::id()));
    let (real, decoy) = (root.join("Dengê"), root.join("DengÃª"));
    copy_tree(&data.join("espeak-ng-data"), &decoy.join("espeak-ng-data"));
    copy_phoneme_table(&data, &real);
    assert!(set_data_directory(real));

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&root).expect("temporary directory removal");
    let message = outcome.expect_err("eSpeak data was loaded from the decoy directory");
    assert!(
        message
            .to_string()
            .contains("Failed to initialize eSpeak-ng, error code"),
        "unexpected error: {message}"
    );
}
