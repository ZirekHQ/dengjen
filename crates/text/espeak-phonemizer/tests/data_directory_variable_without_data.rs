use dengjen_espeak_phonemizer::text_to_phonemes;
use std::fs;
use std::process::Command;

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const ESPEAK_DATA_PATH: &str = "ESPEAK_DATA_PATH";
const CHILD: &str = "DENGJEN_TEST_CHILD";

/// The check runs in a child process that offers real data as a fallback.
#[test]
fn a_variable_that_names_a_directory_without_data_is_an_error() {
    if std::env::var_os(CHILD).is_some() {
        return assert_the_variable_is_refused();
    }
    let Some(fallback) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let empty = std::env::temp_dir().join(format!("dengjen-variable-{}", std::process::id()));
    fs::create_dir_all(&empty).expect("temporary directory");

    let status = Command::new(std::env::current_exe().expect("test executable"))
        .env(CHILD, "1")
        .env(ESPEAK_DATA_PATH, fallback)
        .env(DENGJEN_ESPEAKNG_DATA_DIRECTORY, &empty)
        .status()
        .expect("child test process");

    fs::remove_dir_all(&empty).expect("temporary directory removal");
    assert!(status.success(), "the child test failed: {status}");
}

fn assert_the_variable_is_refused() {
    let directory = std::env::var(DENGJEN_ESPEAKNG_DATA_DIRECTORY).expect("variable");

    let message = text_to_phonemes("test", "en-US", None, false, false)
        .expect_err("eSpeak data was loaded from elsewhere")
        .to_string();

    let refusal = format!(
        "Failed to initialize eSpeak-ng: no usable data in `{directory}` \
         (set by `{DENGJEN_ESPEAKNG_DATA_DIRECTORY}`)"
    );
    assert!(message.contains(&refusal), "unexpected error: {message}");
}
