#![cfg(feature = "espeak")]

use dengjen_espeak_phonemizer::text_to_phonemes;
use dengjen_sapi::engine::init_runtime;

/// Holds with and without eSpeak NG data, because a failed initialization is final too.
#[test]
fn the_runtime_refuses_to_start_when_espeak_already_chose_its_data() {
    let _ = text_to_phonemes("test", "en-US", None, false, false);

    let outcome = init_runtime(&std::env::temp_dir());

    assert_eq!(
        outcome,
        Err("eSpeak-ng started before its data directory was set".to_owned())
    );
}
