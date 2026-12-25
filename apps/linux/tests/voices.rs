// Installed voices and the voices directory.
use std::fs;
use std::path::{Path, PathBuf};

use dengjen_gtk::voices::{
    config_path, installed_voices, installed_voices_in, resolve, voices_dir, SUGGESTED_VOICE,
};
use dengjen_voices::{resolve_voices_dir, PIPER_MODEL_TYPE, VOICES_DIR_ENV};

fn install(dir: &Path, key: &str) {
    let voice = dir.join("piper").join(key);
    fs::create_dir_all(&voice).unwrap();
    fs::write(voice.join(format!("{key}.onnx.json")), "{}").unwrap();
}

fn half_install(dir: &Path, key: &str) {
    fs::create_dir_all(dir.join("piper").join(key)).unwrap();
}

#[test]
fn suggested_voice_is_the_kurmanji_berfin_voice() {
    assert_eq!(SUGGESTED_VOICE, "ku_TR-berfin_renas-medium");
}

#[test]
fn resolve_prefers_env_over_data_dir() {
    let env = PathBuf::from("env-voices");
    let data = PathBuf::from("data-home");
    assert_eq!(resolve(Some(env.clone()), Some(data)), Some(env));
}

#[test]
fn resolve_falls_back_to_dengjen_voices_under_the_data_dir() {
    let data = PathBuf::from("data-home");
    assert_eq!(
        resolve(None, Some(data.clone())),
        Some(data.join("dengjen").join("voices"))
    );
}

#[test]
fn resolve_env_alone_and_nothing_at_all() {
    let env = PathBuf::from("env-voices");
    assert_eq!(resolve(Some(env.clone()), None), Some(env));
    assert_eq!(resolve(None, None), None);
}

#[test]
fn resolve_matches_dengjen_voices_for_every_combination() {
    let envs = [None, Some(PathBuf::from("e"))];
    let datas = [None, Some(PathBuf::from("d"))];
    for env in &envs {
        for data in &datas {
            assert_eq!(
                resolve(env.clone(), data.clone()),
                resolve_voices_dir(None, env.clone(), data.clone()),
                "env {env:?} data {data:?}"
            );
        }
    }
}

// The only test in this process that touches the environment
#[test]
fn voices_dir_reads_the_voices_dir_environment_variable() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var(VOICES_DIR_ENV, dir.path());
    assert_eq!(voices_dir(), Some(dir.path().to_path_buf()));
}

#[test]
fn config_path_is_piper_key_key_onnx_json() {
    let dir = Path::new("voices-root");
    let key = "ku_TR-berfin_renas-medium";
    assert_eq!(
        config_path(dir, key),
        dir.join("piper")
            .join(key)
            .join("ku_TR-berfin_renas-medium.onnx.json")
    );
    assert_eq!(
        config_path(dir, key),
        dengjen_voices::config_path(dir, PIPER_MODEL_TYPE, key)
    );
}

#[test]
fn installed_voices_lists_complete_voices_kurmanji_first() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["en_US-lessac-medium", "ku_TR-berfin_renas-medium"] {
        install(dir.path(), key);
    }
    half_install(dir.path(), "half");
    assert_eq!(
        installed_voices(dir.path()),
        ["ku_TR-berfin_renas-medium", "en_US-lessac-medium"]
    );
}

// Only keys that start with "ku_" sort first
#[test]
fn installed_voices_orders_ku_underscore_keys_first_then_the_rest_by_key() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["kmr", "kuX", "ku_TR-b", "en", "ku", "zz", "ar", "ku_IQ-a"] {
        install(dir.path(), key);
    }
    assert_eq!(
        installed_voices(dir.path()),
        ["ku_IQ-a", "ku_TR-b", "ar", "en", "kmr", "ku", "kuX", "zz"]
    );
}

// Plain byte order: uppercase before lowercase.
#[test]
fn installed_voices_sorts_by_bytes_not_case_folded() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["c_voice", "B_voice", "a_voice"] {
        install(dir.path(), key);
    }
    assert_eq!(
        installed_voices(dir.path()),
        ["B_voice", "a_voice", "c_voice"]
    );
}

#[test]
fn half_installed_voices_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    half_install(dir.path(), "no_config");
    let config_is_dir = dir.path().join("piper").join("dir_config");
    fs::create_dir_all(config_is_dir.join("dir_config.onnx.json")).unwrap();
    install(dir.path(), "ok");
    assert_eq!(installed_voices(dir.path()), ["ok"]);
}

#[test]
fn a_voice_with_a_config_but_no_model_file_is_still_listed() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_only_config");
    assert_eq!(installed_voices(dir.path()), ["ku_only_config"]);
}

#[test]
fn missing_voices_dir_or_piper_dir_lists_nothing() {
    let dir = tempfile::tempdir().unwrap();
    assert!(installed_voices(&dir.path().join("absent")).is_empty());
    assert!(installed_voices(dir.path()).is_empty());
}

#[test]
fn files_under_piper_are_not_voices() {
    let dir = tempfile::tempdir().unwrap();
    let piper = dir.path().join("piper");
    fs::create_dir_all(&piper).unwrap();
    fs::write(piper.join("ku_stray"), "x").unwrap();
    fs::write(piper.join("ku_stray.onnx.json"), "{}").unwrap();
    install(dir.path(), "real");
    assert_eq!(installed_voices(dir.path()), ["real"]);
}

#[test]
fn piper_being_a_file_lists_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("piper"), "x").unwrap();
    assert!(installed_voices(dir.path()).is_empty());
}

#[test]
fn installed_voices_in_none_is_empty() {
    assert!(installed_voices_in(None).is_empty());
}

#[test]
fn installed_voices_in_some_matches_installed_voices() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["en_US-lessac-medium", "ku_TR-berfin_renas-medium"] {
        install(dir.path(), key);
    }
    assert_eq!(
        installed_voices_in(Some(dir.path())),
        ["ku_TR-berfin_renas-medium", "en_US-lessac-medium"]
    );
    assert_eq!(
        installed_voices_in(Some(dir.path())),
        installed_voices(dir.path())
    );
}
