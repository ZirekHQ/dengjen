#![cfg(target_os = "linux")]

use dengjen_espeak_phonemizer::text_to_phonemes;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::Command;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const ESPEAK_DATA_PATH: &str = "ESPEAK_DATA_PATH";
const CHILD: &str = "DENGJEN_TEST_CHILD";

/// The check runs in a child process that offers real data as a fallback.
#[test]
fn a_variable_that_is_not_utf8_is_an_error() {
    if std::env::var_os(CHILD).is_some() {
        return assert_the_variable_is_refused();
    }
    let Some(fallback) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let status = Command::new(std::env::current_exe().expect("test executable"))
        .env(CHILD, "1")
        .env(ESPEAK_DATA_PATH, fallback)
        .env(
            DENGJEN_ESPEAKNG_DATA_DIRECTORY,
            OsStr::from_bytes(b"/nowhere/Deng\xff"),
        )
        .status()
        .expect("child test process");
    assert!(status.success(), "the child test failed: {status}");
}

fn assert_the_variable_is_refused() {
    let message = text_to_phonemes("test", "en-US", None, false, false)
        .expect_err("eSpeak data was loaded from elsewhere")
        .to_string();

    let refusal = format!(
        "Failed to initialize eSpeak-ng: the path `/nowhere/Deng\u{fffd}` is not valid UTF-8 \
         (set by `{DENGJEN_ESPEAKNG_DATA_DIRECTORY}`)"
    );
    assert!(message.contains(&refusal), "unexpected error: {message}");
}
