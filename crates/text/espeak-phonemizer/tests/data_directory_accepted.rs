use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::path::PathBuf;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";

#[test]
fn a_set_directory_that_holds_data_is_used() {
    let Some(directory) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    assert!(set_data_directory(PathBuf::from(directory)));

    let phonemes = text_to_phonemes("test", "en-US", None, false, false).expect("phonemes");

    assert_eq!(phonemes.join(""), "tˈɛst.");
}
