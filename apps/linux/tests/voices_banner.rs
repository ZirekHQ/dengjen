// An unreadable voices folder is an error the banner names.
use std::fs;
use std::path::Path;

use dengjen_gtk::voices::{installed_voices, list_voices, list_voices_in, voices_banner};

const NO_VOICE: &str =
    "No voice is installed. Install one with: dengjen voices install ku_TR-berfin_renas-medium";

fn install(dir: &Path, key: &str) {
    let voice = dir.join("piper").join(key);
    fs::create_dir_all(&voice).unwrap();
    fs::write(voice.join(format!("{key}.onnx.json")), "{}").unwrap();
}

#[test]
fn list_voices_lists_the_same_voices_as_installed_voices() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["en_US-lessac-medium", "ku_TR-berfin_renas-medium"] {
        install(dir.path(), key);
    }
    let listed = list_voices(dir.path()).unwrap();
    assert_eq!(listed, ["ku_TR-berfin_renas-medium", "en_US-lessac-medium"]);
    assert_eq!(listed, installed_voices(dir.path()));
}

#[test]
fn a_missing_voices_folder_holds_no_voices() {
    let dir = tempfile::tempdir().unwrap();
    assert!(list_voices(dir.path()).unwrap().is_empty());
    assert!(list_voices(&dir.path().join("absent")).unwrap().is_empty());
    assert!(list_voices_in(None).unwrap().is_empty());
}

#[test]
fn a_piper_folder_that_is_a_file_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let piper = dir.path().join("piper");
    fs::write(&piper, "x").unwrap();
    let error = list_voices(dir.path()).unwrap_err();
    assert_eq!(error.folder, piper);
    let message = error.to_string();
    let prefix = format!("Cannot read the voices folder {}: ", piper.display());
    assert!(message.starts_with(&prefix), "{message}");
    assert!(message.len() > prefix.len(), "{message}");
}

#[test]
fn list_voices_in_reports_the_error_of_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("piper"), "x").unwrap();
    assert!(list_voices_in(Some(dir.path())).is_err());
}

#[test]
fn the_banner_is_hidden_when_a_voice_is_installed() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_TR-berfin_renas-medium");
    assert_eq!(voices_banner(&list_voices(dir.path())), None);
}

#[test]
fn the_banner_asks_for_a_voice_when_none_is_installed() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        voices_banner(&list_voices(dir.path())).as_deref(),
        Some(NO_VOICE)
    );
}

#[test]
fn the_banner_names_the_folder_and_the_error_when_the_folder_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("piper"), "x").unwrap();
    let listed = list_voices(dir.path());
    let expected = listed.as_ref().unwrap_err().to_string();
    assert_eq!(voices_banner(&listed), Some(expected));
}
