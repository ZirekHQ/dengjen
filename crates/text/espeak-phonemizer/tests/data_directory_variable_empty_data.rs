use dengjen_espeak_phonemizer::text_to_phonemes;
use std::{env, fs, process};

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";

#[test]
fn a_variable_whose_data_folder_is_empty_is_an_error_that_names_the_variable() {
    let directory = env::temp_dir().join(format!("dengjen-empty-data-{}", process::id()));
    fs::create_dir_all(directory.join("espeak-ng-data")).expect("temporary directory");
    env::set_var(DENGJEN_ESPEAKNG_DATA_DIRECTORY, &directory);

    let outcome = text_to_phonemes("test", "en-US", None, false, false);

    fs::remove_dir_all(&directory).expect("temporary directory removal");
    let message = outcome
        .expect_err("an empty folder has no data")
        .to_string();
    let refusal = format!(
        "no usable data in `{}` (set by `{DENGJEN_ESPEAKNG_DATA_DIRECTORY}`)",
        directory.display()
    );
    assert!(message.contains(&refusal), "unexpected error: {message}");
}
