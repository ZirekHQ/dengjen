//! What a voice list must satisfy: files for every voice (RULE-101), path segments within the limit
//! (RULE-103) and a SHA-256 digest for every installed file (SEC-003, RULE-239).
mod common;

use common::*;
use dengjen_voices::manager::REQUIRE_SHA256_VAR;
use dengjen_voices::{Catalogue, Digest, VoiceError, VoiceManager};
use serde_json::json;
use std::path::Path;
use std::process::Command;

const MD5_OF_ABC: &str = "900150983cd24fb0d6963f7d28e17f72";
const CHILD_CASE: &str = "DENGJEN_TEST_CHILD_CASE";
const MD5_PATH: &str = "ku/x/MODEL_CARD";
const MD5_URL: &str = "https://files.test/ku/x/MODEL_CARD";

// ---- RULE-101 ----

#[test]
fn rule101_a_voice_with_an_empty_file_list_makes_the_catalogue_invalid() {
    let result = Catalogue::from_slice(&catalogue_json(KEY, &[]));
    assert!(
        matches!(result, Err(VoiceError::CatalogueParse(_))),
        "{result:?}"
    );
}

#[test]
fn rule101_one_voice_without_files_rejects_the_whole_catalogue() {
    let good =
        serde_json::from_slice::<serde_json::Value>(&catalogue_json("ku_a", &[("m.onnx", b"x")]))
            .unwrap();
    let empty = serde_json::from_slice::<serde_json::Value>(&catalogue_json("ku_b", &[])).unwrap();
    let mut both = good.as_object().unwrap().clone();
    both.extend(empty.as_object().unwrap().clone());
    let result = Catalogue::from_slice(&serde_json::to_vec(&both).unwrap());
    assert!(
        matches!(result, Err(VoiceError::CatalogueParse(_))),
        "{result:?}"
    );
}

// ---- RULE-103 ----

fn single(path: &str) -> Result<Catalogue, VoiceError> {
    Catalogue::from_slice(&catalogue_json(KEY, &[(path, b"abc")]))
}

#[test]
fn rule103_a_path_segment_of_256_bytes_is_rejected_when_the_catalogue_is_read() {
    let path = format!("ku/{}", "a".repeat(256));
    assert_eq!(single(&path).err(), Some(VoiceError::UnsafePath(path)));
}

#[test]
fn rule103_a_segment_of_256_bytes_made_of_two_byte_letters_is_rejected() {
    let path = format!("ku/{}", "\u{e9}".repeat(128));
    assert_eq!(single(&path).err(), Some(VoiceError::UnsafePath(path)));
}

#[test]
fn rule103_a_path_segment_of_255_bytes_is_accepted() {
    let path = format!("ku/{}", "a".repeat(255));
    assert_eq!(single(&path).map(|catalogue| catalogue.len()), Ok(1));
}

// Windows limits a whole path to 260 characters, which the folder and this name exceed.
#[cfg(not(windows))]
#[test]
fn rule103_a_file_named_with_exactly_255_bytes_installs() {
    let name = "a".repeat(255);
    let data = b"payload".to_vec();
    let dir = tmp();
    let (fake, state) = Fake::empty();
    state.put(&format!("{FILES}/ku/{name}"), &data);
    let manager = manager(dir.path(), fake);
    manager.set_catalogue(
        Catalogue::from_slice(&catalogue_json(KEY, &[(&format!("ku/{name}"), &data)])).unwrap(),
    );

    let result = install(&manager);

    assert_eq!(result, Ok(()));
    assert_eq!(
        std::fs::read(installed_dir(dir.path()).join(&name)).unwrap(),
        data
    );
}

// ---- SEC-003 / RULE-239 ----

fn md5_catalogue(extra_sha: Option<&[u8]>) -> Vec<u8> {
    let mut files = serde_json::Map::new();
    files.insert(
        MD5_PATH.into(),
        json!({"size_bytes": 3, "md5_digest": MD5_OF_ABC}),
    );
    if let Some(data) = extra_sha {
        files.insert("ku/x/m.onnx".into(), file_entry(data));
    }
    serde_json::to_vec(&json!({KEY: {
        "key": KEY, "name": "x", "quality": "medium", "num_speakers": 1,
        "language": {"code": "ku_TR", "family": "ku"}, "files": files
    }}))
    .unwrap()
}

fn serve_md5(extra_sha: Option<&[u8]>) -> (Fake, std::sync::Arc<State>) {
    let (fake, state) = Fake::empty();
    state.put(CATALOGUE_URL, &md5_catalogue(extra_sha));
    state.put(MD5_URL, b"abc");
    if let Some(data) = extra_sha {
        state.put("https://files.test/ku/x/m.onnx", data);
    }
    (fake, state)
}

fn assert_refused_without_download(dir: &Path, manager: &VoiceManager<Fake>, state: &State) {
    assert_eq!(manager.fetch_catalogue(), Ok(1));
    let outcome = install(manager);
    let reason = match &outcome {
        Err(VoiceError::CatalogueParse(reason)) => reason.clone(),
        other => panic!("expected CatalogueParse, got {other:?}"),
    };
    assert!(reason.contains("MODEL_CARD"), "{reason}");
    assert_eq!(state.file_requests(), Vec::<String>::new());
    assert_eq!(manager.installed(), Ok(vec![]));
    assert!(!dir.join(".staging").exists());
    assert!(!installed_dir(dir).exists());
}

#[test]
fn sec003_rule239_a_voice_with_only_an_md5_digest_is_refused_without_any_file_download() {
    let dir = tmp();
    let (fake, state) = serve_md5(None);
    assert_refused_without_download(dir.path(), &manager(dir.path(), fake), &state);
}

#[test]
fn sec003_rule239_turning_the_strict_setting_off_does_not_weaken_it() {
    let dir = tmp();
    let (fake, state) = serve_md5(None);
    let lax = manager(dir.path(), fake).requiring_sha256(false);
    assert_refused_without_download(dir.path(), &lax, &state);
}

#[test]
fn sec003_rule239_one_md5_only_file_in_a_voice_refuses_the_whole_voice() {
    let dir = tmp();
    let (fake, state) = serve_md5(Some(b"onnx bytes"));
    let lax = manager(dir.path(), fake).requiring_sha256(false);
    assert_refused_without_download(dir.path(), &lax, &state);
}

#[test]
fn sec003_rule239_the_public_items_stay_for_semver() {
    assert_eq!(REQUIRE_SHA256_VAR, "DENGJEN_REQUIRE_SHA256");
    let digest = Digest::Md5(MD5_OF_ABC.to_owned());
    assert_eq!(digest.hex(), MD5_OF_ABC);
    assert!(digest.is_well_formed());
    let dir = tmp();
    let _ = manager(dir.path(), Fake::empty().0).requiring_sha256(true);
}

#[test]
fn sec003_rule239_the_environment_setting_does_not_weaken_it() {
    for value in ["0", "", "true", "1"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "child_md5_refusal",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_CASE, "1")
            .env(REQUIRE_SHA256_VAR, value)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "env {value:?}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn child_md5_refusal() {
    if std::env::var_os(CHILD_CASE).is_none() {
        return;
    }
    let dir = tmp();
    let (fake, state) = serve_md5(None);
    assert_refused_without_download(dir.path(), &manager(dir.path(), fake), &state);
}
