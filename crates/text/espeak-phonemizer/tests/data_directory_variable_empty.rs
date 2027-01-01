use dengjen_espeak_phonemizer::text_to_phonemes;
use std::process::Command;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const ESPEAK_DATA_PATH: &str = "ESPEAK_DATA_PATH";
const CHILD: &str = "DENGJEN_TEST_CHILD";

#[test]
fn an_empty_variable_counts_as_unset() {
    if std::env::var_os(CHILD).is_some() {
        let phonemes = text_to_phonemes("test", "en-US", None, false, false).expect("phonemes");
        assert_eq!(phonemes.join(""), "tˈɛst.");
        return;
    }
    let Some(data) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };

    let status = Command::new(std::env::current_exe().expect("test executable"))
        .env(CHILD, "1")
        .env(ESPEAK_DATA_PATH, data)
        .env(DENGJEN_ESPEAKNG_DATA_DIRECTORY, "")
        .status()
        .expect("child test process");

    assert!(status.success(), "the child test failed: {status}");
}
