//! When the Japanese dictionary is loaded and how a bad one fails.
//! A binary of its own, because these tests change the process environment.

#![cfg(feature = "japanese")]

#[path = "kokoro/common.rs"]
mod common;

use common::{speaker, Model, Voice};
use dengjen_tts_core::DengjenError;
use serde_json::json;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const DICT: &str = "DENGJEN_JA_DICT_DIR";
const UNSET: &str =
    "Japanese presets need a jpreprocess dictionary: set DENGJEN_JA_DICT_DIR to its directory";

/// Holds the environment lock and restores the variable on drop, also after a panic.
struct Env {
    real: OsString,
    _guard: MutexGuard<'static, ()>,
}

impl Env {
    fn lock() -> Self {
        static LOCK: Mutex<()> = Mutex::new(());
        let guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let real = std::env::var_os(DICT).expect("set DENGJEN_JA_DICT_DIR to run japanese tests");
        Self {
            real,
            _guard: guard,
        }
    }

    fn set(&self, value: impl AsRef<OsStr>) {
        std::env::set_var(DICT, value);
    }

    fn unset(&self) {
        std::env::remove_var(DICT);
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        std::env::set_var(DICT, &self.real);
    }
}

fn phonemize(model: &Model, text: &str) -> Result<Vec<String>, DengjenError> {
    model.phonemize_text(text).map(|p| p.sentences().to_vec())
}

fn load_message(voice: &Voice) -> String {
    let error = voice.load_error();
    match error.kind() {
        DengjenError::FailedToLoadResource(message) => message.clone(),
        _ => panic!("expected FailedToLoadResource, got {error:?}"),
    }
}

fn assert_dictionary_fails_at_load(env: &Env, path: &Path) {
    env.set(path);
    let message = load_message(&Voice::new("echo", &["jf_a"]));
    let prefix = format!(
        "Failed to load the Japanese dictionary at `{}` (set by {DICT}): ",
        path.display()
    );
    assert!(
        message.starts_with(&prefix) && message.len() > prefix.len(),
        "{message}"
    );
}

#[test]
fn rule020_an_unset_variable_loads_and_fails_at_use() {
    let env = Env::lock();
    env.unset();
    let model = Voice::new("echo", &["jf_a"]).load();
    for text in ["はい", ""] {
        let result = phonemize(&model, text);
        assert!(
            matches!(&result, Err(e) if matches!(e.kind(), DengjenError::PhonemizationError(m) if m == UNSET)),
            "{result:?}"
        );
    }
}

#[test]
fn rule020_a_missing_folder_fails_at_load() {
    let env = Env::lock();
    let dir = tempfile::tempdir().unwrap();
    assert_dictionary_fails_at_load(&env, &dir.path().join("absent"));
}

#[test]
fn rule020_an_empty_folder_fails_at_load() {
    let env = Env::lock();
    let dir = tempfile::tempdir().unwrap();
    assert_dictionary_fails_at_load(&env, dir.path());
}

#[test]
fn rule020_a_regular_file_fails_at_load() {
    let env = Env::lock();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, b"x").unwrap();
    assert_dictionary_fails_at_load(&env, &file);
}

fn corrupt_copy(real: &Path) -> tempfile::TempDir {
    let broken = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(real).unwrap().map(Result::unwrap) {
        std::fs::copy(entry.path(), broken.path().join(entry.file_name())).unwrap();
    }
    std::fs::write(broken.path().join("dict.words"), b"garbage").unwrap();
    broken
}

#[test]
fn rule020_a_corrupt_dictionary_fails_at_load() {
    let env = Env::lock();
    let broken = corrupt_copy(&PathBuf::from(&env.real));
    assert_dictionary_fails_at_load(&env, broken.path());
}

#[test]
fn rule020_any_voice_starting_with_j_needs_the_dictionary() {
    let env = Env::lock();
    env.set("/nonexistent/ja-dict");
    let message = load_message(&Voice::new("echo", &["af_a", "jf_b"]));
    assert!(message.contains(DICT), "{message}");
}

#[test]
fn rule020_other_voices_do_not_read_the_dictionary() {
    let env = Env::lock();
    env.set("/nonexistent/ja-dict");
    Voice::new("echo", &["af_a", "xj_b", "Jf_c"]).load();
}

#[test]
fn rule020_a_non_japanese_voice_works_without_the_dictionary() {
    let env = Env::lock();
    env.unset();
    let model = Voice::new("echo", &["jf_a", "af_b"]).load();
    model.set_fallback_synthesis_config(&speaker(1)).unwrap();
    let result = phonemize(&model, "hello");
    assert_eq!(result.is_ok(), cfg!(feature = "espeak"), "{result:?}");
    let message = result.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(!message.contains(DICT), "{message}");
}

#[test]
fn rule020_a_loaded_dictionary_survives_a_later_change() {
    let env = Env::lock();
    let model = Voice::new("echo", &["jf_a"]).load();
    env.set("/nonexistent/ja-dict");
    let phonemes = model.phonemize_text("はい").unwrap();
    assert_eq!(phonemes.sentences().to_vec(), vec!["hai".to_string()]);
}

#[test]
fn rule020_setting_the_variable_after_load_has_no_effect() {
    let env = Env::lock();
    env.unset();
    let model = Voice::new("echo", &["jf_a"]).load();
    env.set(&env.real);
    let result = phonemize(&model, "はい");
    assert!(
        matches!(&result, Err(e) if matches!(e.kind(), DengjenError::PhonemizationError(m) if m == UNSET)),
        "{result:?}"
    );
}

fn assert_reported_before_the_dictionary(voice: Voice, expected: &str) {
    let env = Env::lock();
    env.set("/nonexistent/ja-dict");
    let message = load_message(&voice);
    assert!(
        message.contains(expected) && !message.contains(DICT),
        "{message}"
    );
}

#[test]
fn rule020_a_network_error_comes_before_the_dictionary_error() {
    let voice = Voice::new("echo", &["jf_a"]).set("model_path", json!("absent.onnx"));
    assert_reported_before_the_dictionary(voice, "Failed to load Kokoro ONNX model at `");
}

#[test]
fn rule020_a_vocabulary_error_comes_before_the_dictionary_error() {
    let voice = Voice::new("echo", &["jf_a"]).set("vocab_path", json!("absent.json"));
    assert_reported_before_the_dictionary(voice, "absent.json");
}

#[test]
fn rule020_a_style_error_comes_before_the_dictionary_error() {
    let voice = Voice::new("echo", &["jf_a"]);
    voice.write("voices/jf_a.bin", b"short");
    assert_reported_before_the_dictionary(voice, "jf_a");
}
