#![cfg(target_os = "linux")]

use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::Path;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";

/// The decoy has the name that a lossy conversion of the real directory's name produces.
#[test]
fn a_directory_whose_name_is_not_utf8_never_selects_another_directory() {
    let Some(data) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let root = std::env::temp_dir().join(format!("dengjen-non-utf8-{}", std::process::id()));
    let real = root.join(OsStr::from_bytes(b"Deng\xff"));
    let decoy = root.join("Deng\u{fffd}");
    fs::create_dir_all(real.join("espeak-ng-data")).expect("real directory");
    fs::create_dir_all(&decoy).expect("decoy directory");
    symlink(
        Path::new(&data).join("espeak-ng-data"),
        decoy.join("espeak-ng-data"),
    )
    .expect("decoy data");
    assert!(set_data_directory(real.clone()));

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&root).expect("temporary directory removal");
    let message = outcome.expect_err("eSpeak data was loaded from the decoy directory");
    let refusal = format!(
        "Failed to initialize eSpeak-ng: the path `{}` is not valid UTF-8",
        real.display()
    );
    assert!(
        message.to_string().contains(&refusal),
        "unexpected error: {message}"
    );
}
