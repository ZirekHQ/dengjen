// The engine.
//
// These tests need a real voice. Set DENGJEN_GTK_TEST_VOICES_DIR to a voices directory that
// holds piper/ku_TR-berfin_renas-medium. Unset: each test prints a skip line and passes.
// Set but the voice fails to load: the test fails.
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use dengjen_gtk::engine::{start_runtime, Engine, EngineError, Voice};
use dengjen_gtk::voices::{config_path, SUGGESTED_VOICE};

const SENTENCE: &str = "Silav, tu çawa yî?";

fn fixture() -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("DENGJEN_GTK_TEST_VOICES_DIR").map(PathBuf::from) else {
        println!("skipped: DENGJEN_GTK_TEST_VOICES_DIR is not set");
        return None;
    };
    static RUNTIME: OnceLock<Result<(), String>> = OnceLock::new();
    let started = RUNTIME.get_or_init(|| start_runtime().map_err(|error| error.to_string()));
    assert_eq!(started, &Ok(()), "ONNX Runtime failed to start");
    Some(dir)
}

fn voice(key: &str, rate: Option<u8>) -> Voice {
    Voice {
        key: key.to_owned(),
        rate,
        pitch: None,
    }
}

fn configured_sample_rate(dir: &std::path::Path) -> u32 {
    let json = fs::read_to_string(config_path(dir, SUGGESTED_VOICE)).unwrap();
    let after_key = json.split("\"sample_rate\"").nth(1).unwrap();
    let digits: String = after_key
        .trim_start_matches([':', ' ', '\n', '\r', '\t'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap()
}

// The clip carries the voice's channel count (one for Piper voices)
#[test]
fn speak_returns_the_voice_sample_rate_channels_and_samples() {
    let Some(dir) = fixture() else { return };
    let mut engine = Engine::new(dir.clone());
    let clip = engine
        .speak(&voice(SUGGESTED_VOICE, None), SENTENCE)
        .unwrap();
    assert_eq!(clip.sample_rate, 22_050);
    assert_eq!(clip.sample_rate, configured_sample_rate(&dir));
    assert_eq!(clip.channels, 1);
    assert!(!clip.samples.is_empty());
    assert!(clip.samples.iter().any(|sample| *sample != 0));
}

#[test]
fn a_different_rate_changes_the_sample_count() {
    let Some(dir) = fixture() else { return };
    let mut engine = Engine::new(dir);
    let normal = engine
        .speak(&voice(SUGGESTED_VOICE, None), SENTENCE)
        .unwrap();
    let fast = engine
        .speak(&voice(SUGGESTED_VOICE, Some(50)), SENTENCE)
        .unwrap();
    assert_eq!(fast.sample_rate, normal.sample_rate);
    assert_ne!(fast.samples.len(), normal.samples.len());
}

#[test]
fn speak_loads_the_voice_and_reports_it_as_loaded() {
    let Some(dir) = fixture() else { return };
    let mut engine = Engine::new(dir);
    assert_eq!(engine.loaded_voice(), None);
    engine
        .speak(&voice(SUGGESTED_VOICE, None), SENTENCE)
        .unwrap();
    assert_eq!(engine.loaded_voice(), Some(SUGGESTED_VOICE));
}

#[test]
fn an_uninstalled_voice_is_a_load_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::new(dir.path().to_path_buf());
    assert!(matches!(
        engine.speak(&voice("xx_XX-nothing-low", None), SENTENCE),
        Err(EngineError::Load(_))
    ));
}

// The old voice is dropped before the new one loads
#[test]
fn an_unknown_voice_fails_and_leaves_no_voice_loaded() {
    let Some(dir) = fixture() else { return };
    let mut engine = Engine::new(dir);
    assert!(engine
        .speak(&voice("xx_XX-nothing-low", None), SENTENCE)
        .is_err());
    assert_eq!(engine.loaded_voice(), None);

    engine
        .speak(&voice(SUGGESTED_VOICE, None), SENTENCE)
        .unwrap();
    assert_eq!(engine.loaded_voice(), Some(SUGGESTED_VOICE));
    assert!(engine
        .speak(&voice("xx_XX-nothing-low", None), SENTENCE)
        .is_err());
    assert_eq!(engine.loaded_voice(), None);
}

#[test]
fn switching_back_to_a_voice_after_a_failed_switch_reloads_it() {
    let Some(dir) = fixture() else { return };
    let mut engine = Engine::new(dir);
    let first = engine
        .speak(&voice(SUGGESTED_VOICE, None), SENTENCE)
        .unwrap();
    assert!(engine
        .speak(&voice("xx_XX-nothing-low", None), SENTENCE)
        .is_err());
    let again = engine
        .speak(&voice(SUGGESTED_VOICE, None), SENTENCE)
        .unwrap();
    assert_eq!(engine.loaded_voice(), Some(SUGGESTED_VOICE));
    assert_eq!(again.sample_rate, first.sample_rate);
    assert!(!again.samples.is_empty());
}

#[test]
fn save_writes_a_riff_wave_file() {
    let Some(dir) = fixture() else { return };
    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("read.wav");
    let mut engine = Engine::new(dir);
    engine
        .save(&voice(SUGGESTED_VOICE, None), SENTENCE, &path)
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.len() > 44);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(engine.loaded_voice(), Some(SUGGESTED_VOICE));
}

#[test]
fn save_with_an_unknown_voice_fails_and_writes_nothing() {
    let Some(dir) = fixture() else { return };
    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("never.wav");
    let mut engine = Engine::new(dir);
    assert!(engine
        .save(&voice("xx_XX-nothing-low", None), SENTENCE, &path)
        .is_err());
    assert!(!path.exists());
    assert_eq!(engine.loaded_voice(), None);
}
