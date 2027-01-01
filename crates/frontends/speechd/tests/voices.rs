use std::path::Path;

use dengjen_speechd::voices::{installed_keys, language_of, matches_language, pick_voice};
use dengjen_speechd::Settings;

fn install(voices_dir: &Path, key: &str) {
    let dir = voices_dir.join("piper").join(key);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{key}.onnx.json")), "{}").unwrap();
}

fn keys(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn settings(language: Option<&str>, voice: Option<&str>) -> Settings {
    Settings {
        language: language.map(str::to_owned),
        synthesis_voice: voice.map(str::to_owned),
        ..Settings::default()
    }
}

#[test]
fn the_voice_manager_knows_the_same_phoneme_types_as_piper() {
    let piper: Vec<&str> = dengjen_tts_piper::PhonemeType::names().collect();
    assert_eq!(dengjen_voices::PIPER_PHONEME_TYPES, piper);
}

#[test]
fn rule229_installed_keys_are_the_sorted_directories_with_a_config_file() {
    let dir = tempfile::tempdir().unwrap();
    assert!(installed_keys(dir.path()).is_empty());
    install(dir.path(), "ku_TR-b");
    install(dir.path(), "en_GB-a");
    std::fs::create_dir_all(dir.path().join("piper/de_DE-empty")).unwrap();
    std::fs::create_dir_all(dir.path().join("piper/fr_FR-dir/fr_FR-dir.onnx.json")).unwrap();
    assert_eq!(installed_keys(dir.path()), ["en_GB-a", "ku_TR-b"]);
    // A name that could break a line of the speech-dispatcher protocol is not a voice key.
    install(dir.path(), "en_US bad");
    assert_eq!(installed_keys(dir.path()), ["en_GB-a", "ku_TR-b"]);
}

#[test]
fn rule230_the_language_is_the_first_part_of_the_key() {
    for (key, language) in [
        ("ku_TR-berfin_renas-medium", "ku-TR"),
        ("en_GB-alba-low", "en-GB"),
        ("ku", "ku"),
    ] {
        assert_eq!(language_of(key), language);
    }
}

#[test]
fn rule230_a_language_matches_the_full_tag_or_primary_subtag() {
    for requested in ["KU", "ku", "ku-TR", "ku_TR", "KU-tr"] {
        assert!(matches_language(requested, "ku-TR"), "{requested}");
    }
    for requested in ["k", "ku-IQ", "C", "TR", "ku-", ""] {
        assert!(!matches_language(requested, "ku-TR"), "{requested:?}");
    }
}

#[test]
fn rule230_voice_choice_by_language_falls_back_to_the_first_key() {
    let installed = keys(&["en_GB-alba-low", "ku_TR-x"]);
    for (language, expected) in [
        ("KU", "ku_TR-x"),
        ("ku", "ku_TR-x"),
        ("ku-TR", "ku_TR-x"),
        ("ku_TR", "ku_TR-x"),
        ("KU-tr", "ku_TR-x"),
        ("k", "en_GB-alba-low"),
        ("ku-IQ", "en_GB-alba-low"),
        ("C", "en_GB-alba-low"),
    ] {
        assert_eq!(
            pick_voice(&installed, &settings(Some(language), None)),
            Some(expected),
            "{language}"
        );
    }
}

#[test]
fn rule229_the_named_voice_wins_then_the_language_then_the_first() {
    let installed = keys(&["de_DE-a", "en_GB-b", "ku_TR-c", "ku_TR-d"]);
    for (language, voice, expected) in [
        (Some("ku"), Some("en_GB-b"), "en_GB-b"),
        (Some("ku"), Some("missing"), "ku_TR-c"),
        (Some("ku"), Some("EN_GB-b"), "ku_TR-c"),
        (Some("ku"), None, "ku_TR-c"),
        (None, Some("missing"), "de_DE-a"),
        (None, None, "de_DE-a"),
    ] {
        assert_eq!(
            pick_voice(&installed, &settings(language, voice)),
            Some(expected),
            "{language:?} {voice:?}"
        );
    }
    assert_eq!(pick_voice(&[], &settings(Some("ku"), Some("x"))), None);
}
