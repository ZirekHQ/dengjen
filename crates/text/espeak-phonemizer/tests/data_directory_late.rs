use dengjen_espeak_phonemizer::{set_data_directory, text_to_phonemes};

/// Holds with and without eSpeak NG data, because a failed initialization is final too.
#[test]
fn a_directory_set_after_initialization_is_reported_as_unused() {
    let _ = text_to_phonemes("test", "en-US", None, false, false);

    assert!(!set_data_directory(std::env::temp_dir()));
}
