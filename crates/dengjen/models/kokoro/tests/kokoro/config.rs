//! The checks on `config.json`.

use crate::audio::{assert_error, speak};
use crate::common::Voice;
use dengjen_tts_core::{DengjenError, ErrorCategory};
use serde_json::{json, Value};
use std::error::Error;
use std::path::Path;

fn assert_parse_error(voice: &Voice, config: &Path, error: &DengjenError) {
    let message = format!("Failed to parse Kokoro config at `{}`", config.display());
    assert_error(error, ErrorCategory::FailedToLoadResource, &message);
    assert!(error.source().is_some(), "{}", voice.dir.path().display());
}

fn assert_text_refused(text: &str) {
    let voice = Voice::new("echo", &["af_x"]);
    voice.write("config.json", text.as_bytes());
    let config = voice.path("config.json");
    let error = dengjen_tts_kokoro::from_config_path(&config)
        .err()
        .expect("the config must be refused");
    assert_parse_error(&voice, &config, &error);
}

#[test]
fn rule109_a_missing_config_file_is_reported_with_its_cause() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    let error = dengjen_tts_kokoro::from_config_path(&config).err().unwrap();
    let message = format!("Failed to open Kokoro config at `{}`", config.display());
    assert_error(&error, ErrorCategory::FailedToLoadResource, &message);
    assert!(error.source().is_some());
}

#[test]
fn rule109_malformed_json_is_a_parse_error() {
    for text in ["", "{", "[]", "not json"] {
        assert_text_refused(text);
    }
}

#[test]
fn rule109_each_field_is_required() {
    for field in [
        "model_type",
        "model_path",
        "voices_dir",
        "vocab_path",
        "sample_rate",
        "voices",
    ] {
        let mut voice = Voice::new("echo", &["af_x"]);
        voice.config.as_object_mut().unwrap().remove(field);
        assert_text_refused(&voice.config.to_string());
    }
}

#[test]
fn rule109_a_field_of_the_wrong_type_is_a_parse_error() {
    let wrong = [
        ("model_type", json!(1)),
        ("model_path", json!(null)),
        ("voices_dir", json!(["voices"])),
        ("vocab_path", json!(3)),
        ("sample_rate", json!("24000")),
        ("sample_rate", json!(-1)),
        ("voices", json!("af_x")),
    ];
    for (field, value) in wrong {
        let voice = Voice::new("echo", &["af_x"]).set(field, value);
        assert_text_refused(&voice.config.to_string());
    }
}

#[test]
fn rule109_another_model_type_is_refused_without_a_cause() {
    let voice = Voice::new("echo", &["af_x"]).set("model_type", json!("piper"));
    let error = voice.load_error();
    let message = "Expected model_type \"kokoro\", got \"piper\"";
    assert_error(&error, ErrorCategory::FailedToLoadResource, message);
    assert!(error.source().is_none());
}

fn assert_path_refused(field: &str, value: &str) {
    let voice = Voice::new("echo", &["af_x"]).set(field, Value::from(value));
    let error = voice.load_error();
    let message =
        format!("`{field}` must be a relative path inside the voice directory, also after following symlinks, got `{value}`");
    assert_error(&error, ErrorCategory::InvalidConfiguration, &message);
    assert!(error.source().is_none());
}

fn assert_refused_in_every_path_field(value: &str) {
    for field in ["model_path", "voices_dir", "vocab_path"] {
        assert_path_refused(field, value);
    }
}

#[test]
fn rule089_a_path_that_climbs_is_refused() {
    for value in ["..", "../x", "a/../../x", "a/../x"] {
        assert_refused_in_every_path_field(value);
    }
}

#[test]
fn rule089_an_absolute_path_is_refused() {
    assert_refused_in_every_path_field("/etc/passwd");
}

#[test]
fn rule089_an_empty_path_is_refused() {
    assert_refused_in_every_path_field("");
}

#[test]
fn rule089_paths_with_a_current_directory_prefix_load() {
    let voice = Voice::new("echo", &["af_x"])
        .set("model_path", json!("./model.onnx"))
        .set("voices_dir", json!("./voices"))
        .set("vocab_path", json!("./tokenizer.json"));
    assert_eq!(speak(&voice.load(), "a").len(), 6);
}

#[test]
fn rule109_unknown_extra_fields_are_accepted() {
    let voice = Voice::new("echo", &["af_x"]).set("language", json!("en-us"));
    assert_eq!(speak(&voice.load(), "a").len(), 6);
}

#[test]
fn rule109_a_voice_listed_twice_gets_two_speaker_ids() {
    let model = Voice::new("echo", &["af_x"])
        .set("voices", json!(["af_x", "af_x"]))
        .load();
    let speakers = model.get_speakers().unwrap().unwrap();
    assert_eq!(speakers.len(), 2);
    assert_eq!([&speakers[&0], &speakers[&1]], ["af_x", "af_x"]);
}
