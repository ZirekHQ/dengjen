use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};
use std::fs;
use std::process::Command;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const ESPEAK_DATA_PATH: &str = "ESPEAK_DATA_PATH";
const CHILD: &str = "DENGJEN_TEST_CHILD";

/// eSpeak NG reads `ESPEAK_DATA_PATH` from the environment the process started with, so the
/// check runs in a child process that offers real data as a fallback.
#[test]
fn a_set_directory_without_data_never_falls_back_to_another_installation() {
    if std::env::var_os(CHILD).is_some() {
        return assert_the_empty_directory_is_refused();
    }
    let Some(fallback) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let status = Command::new(std::env::current_exe().expect("test executable"))
        .env(CHILD, "1")
        .env(ESPEAK_DATA_PATH, fallback)
        .status()
        .expect("child test process");
    assert!(status.success(), "the child test failed: {status}");
}

fn assert_the_empty_directory_is_refused() {
    let empty = std::env::temp_dir().join(format!("dengjen-no-espeak-data-{}", std::process::id()));
    fs::create_dir_all(&empty).expect("temporary directory");
    assert!(set_data_directory(empty.clone()));

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&empty).expect("temporary directory removal");
    let message = outcome.expect_err("eSpeak data was loaded from elsewhere");
    let refusal = format!(
        "Failed to initialize eSpeak-ng: no usable data in `{}`",
        empty.display()
    );
    assert!(
        message.to_string().contains(&refusal),
        "unexpected error: {message}"
    );
}
