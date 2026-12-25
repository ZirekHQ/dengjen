//! The voice config file: fields, types, paths and error text.

use crate::audio::{assert_error, echoed_a, speak, SCALES};
use crate::common::{load_error, Voice};
use dengjen_tts_core::ErrorCategory::{FailedToLoadResource, InvalidConfiguration};
use dengjen_tts_melotts::{AudioConfig, InferenceConfig, MeloVoiceConfig, PhonemizerConfig};
use serde_json::{json, Value};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;

fn assert_loads(voice: Voice) {
    assert_eq!(speak(&voice.load(), "a"), echoed_a(0, SCALES));
}

fn assert_unparsable(voice: &Voice, text: &str) {
    voice.write("config.json", text.as_bytes());
    let path = voice.path("config.json");
    let error = load_error(&path);
    let message = format!(
        "Failed to parse MeloTTS voice config at `{}`",
        path.display()
    );
    assert_error(&error, InvalidConfiguration, &message);
    assert!(error.source().is_some(), "{text}");
}

fn assert_value_unparsable(key: &str, value: Value) {
    let voice = Voice::new("echo").set(key, value);
    assert_unparsable(&voice, &voice.config.to_string());
}

#[test]
fn a_missing_config_file_is_a_load_error_with_its_cause() {
    let path = PathBuf::from("/nonexistent/config.json");
    let error = load_error(&path);
    let message = "Failed to read MeloTTS voice config at `/nonexistent/config.json`";
    assert_error(&error, FailedToLoadResource, message);
    assert!(error.source().is_some());
}

#[test]
fn text_that_is_not_a_json_object_is_refused() {
    let voice = Voice::new("echo");
    for text in ["", "{", "[]", "null"] {
        assert_unparsable(&voice, text);
    }
}

#[test]
fn every_required_field_is_needed() {
    for key in [
        "audio",
        "phonemizer",
        "phone_id_map",
        "inference",
        "model_path",
    ] {
        let voice = Voice::new("echo").without(key);
        assert_unparsable(&voice, &voice.config.to_string());
    }
    assert_value_unparsable("audio", json!({}));
    for missing in ["noise_scale", "length_scale", "noise_scale_w"] {
        let mut inference = Voice::new("echo").config["inference"].clone();
        inference.as_object_mut().unwrap().remove(missing);
        assert_value_unparsable("inference", inference);
    }
}

#[test]
fn a_repeated_field_is_refused() {
    let voice = Voice::new("echo");
    let text = voice.config.to_string();
    let repeated = text.replacen('{', r#"{"model_path":"model.onnx","#, 1);
    assert_unparsable(&voice, &repeated);
}

#[test]
fn values_of_the_wrong_type_are_refused() {
    let cases = [
        ("audio", json!({"sample_rate": 44100.0})),
        ("audio", json!({"sample_rate": -1})),
        ("phone_id_map", json!({"a": 4})),
        ("phone_id_map", json!({"a": [1.5]})),
        ("tone_id_map", json!(null)),
        ("tone_id_map", json!({"1": [1]})),
        ("speaker_id_map", json!(null)),
        ("default_speaker_id", json!("0")),
        ("model_path", json!(null)),
    ];
    for (key, value) in cases {
        assert_value_unparsable(key, value);
    }
}

#[test]
fn an_unknown_or_incomplete_phonemizer_is_refused() {
    for phonemizer in [
        json!({"type": "festival", "voice": "en"}),
        json!({"type": "Espeak", "voice": "en-us"}),
        json!({"type": "espeak"}),
        json!({"type": "pinyin"}),
        json!({"voice": "en-us"}),
        json!("espeak"),
    ] {
        assert_value_unparsable("phonemizer", phonemizer);
    }
}

#[test]
fn optional_and_extra_fields_are_accepted() {
    let voice = Voice::new("echo")
        .without("speaker_id_map")
        .set("default_speaker_id", json!(null))
        .set("model_type", json!("anything"))
        .set(
            "phonemizer",
            json!({"type": "espeak", "voice": "en-us", "x": 1}),
        );
    assert_loads(voice);
}

#[test]
fn structures_can_be_written_as_arrays() {
    let voice = Voice::new("echo")
        .set("audio", json!([44100]))
        .set("inference", json!([0.5, 1.5, 0.25]))
        .set("phonemizer", json!(["espeak", "en-us"]));
    assert_loads(voice);
}

#[test]
fn integers_are_accepted_as_scales() {
    let inference = json!({"noise_scale": 0, "length_scale": 2, "noise_scale_w": -1});
    let model = Voice::new("echo").set("inference", inference).load();
    assert_eq!(speak(&model, "a"), echoed_a(0, [0.0, 2.0, -1.0]));
}

fn assert_path_refused(field: &str, value: &str, voice: &Voice) {
    let error = voice.load_error();
    assert_eq!(error.category(), InvalidConfiguration, "{value}: {error}");
    let start = format!("`{field}` must be a relative path inside the voice directory");
    assert!(error.message().starts_with(&start), "{error}");
    let end = format!("got `{value}`");
    assert!(error.message().ends_with(&end), "{error}");
}

#[test]
fn rule089_a_model_path_that_leaves_the_folder_is_refused() {
    for value in [
        "",
        "/etc/model.onnx",
        "..",
        "../model.onnx",
        "a/../../model.onnx",
    ] {
        let voice = Voice::new("echo").set("model_path", json!(value));
        assert_path_refused("model_path", value, &voice);
    }
    let voice = Voice::new("echo");
    let absolute = voice.path("model.onnx").display().to_string();
    let voice = voice.set("model_path", json!(absolute));
    assert_path_refused("model_path", &absolute, &voice);
}

#[test]
fn rule089_a_pinyin_model_dir_that_leaves_the_folder_is_refused() {
    for value in ["", "/models/g2pw", "..", "../g2pw"] {
        let phonemizer = json!({"type": "pinyin", "model_dir": value});
        let voice = Voice::new("echo").set("phonemizer", phonemizer);
        assert_path_refused("phonemizer.model_dir", value, &voice);
    }
}

#[test]
fn rule089_nested_and_dotted_relative_model_paths_load() {
    let voice = Voice::new("echo").set("model_path", json!("./sub/./net.onnx"));
    std::fs::create_dir(voice.path("sub")).unwrap();
    std::fs::rename(voice.path("model.onnx"), voice.path("sub/net.onnx")).unwrap();
    assert_loads(voice);
}

#[test]
fn the_voice_folder_as_the_model_path_is_a_load_error() {
    let error = Voice::new("echo")
        .set("model_path", json!("."))
        .load_error();
    assert_eq!(error.category(), FailedToLoadResource, "{error}");
}

/// The category is left open: the new path check may refuse this before the network loads.
#[test]
fn a_model_path_with_a_trailing_slash_does_not_load() {
    let error = Voice::new("echo")
        .set("model_path", json!("model.onnx/"))
        .load_error();
    let category = error.category();
    assert!(
        [FailedToLoadResource, InvalidConfiguration].contains(&category),
        "{error}"
    );
    assert!(error.message().contains("model.onnx/"), "{error}");
}

const IN_CHILD: &str = "DENGJEN_MELOTTS_TEST_IN_CHILD";

/// Runs `test` (its `module::name` path) again in a child process whose working directory is
/// `dir`, because the working directory is shared by all threads of a process.
fn run_in_child(test: &str, dir: &Path) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture"])
        .current_dir(dir)
        .env(IN_CHILD, "1")
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    let passed = output.status.success() && report.contains("1 passed");
    assert!(
        passed,
        "{report}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_config_path_without_a_folder_is_read_from_the_working_directory() {
    if std::env::var_os(IN_CHILD).is_some() {
        let loaded = dengjen_tts_melotts::from_config_path("config.json".as_ref());
        return assert_eq!(speak(&loaded.unwrap(), "a"), echoed_a(0, SCALES));
    }
    let voice = Voice::new("echo");
    voice.config_path();
    let test = "config::a_config_path_without_a_folder_is_read_from_the_working_directory";
    run_in_child(test, voice.dir.path());
}

#[test]
fn the_config_types_are_public() {
    let config = MeloVoiceConfig {
        audio: AudioConfig { sample_rate: 1 },
        phonemizer: PhonemizerConfig::Espeak { voice: "v".into() },
        phone_id_map: Default::default(),
        tone_id_map: Default::default(),
        speaker_id_map: Default::default(),
        default_speaker_id: None,
        inference: InferenceConfig {
            noise_scale: 0.0,
            length_scale: 1.0,
            noise_scale_w: 2.0,
        },
        model_path: PathBuf::from("m"),
    };
    let copy = config.clone();
    assert_eq!(copy.phonemizer, config.phonemizer);
    assert_eq!(copy.inference.noise_scale_w, 2.0);
}

#[test]
fn the_config_parts_can_be_deserialized() {
    let json = json!({"type": "pinyin", "model_dir": "g2pw"});
    let phonemizer: PhonemizerConfig = serde_json::from_value(json).unwrap();
    let model_dir = PathBuf::from("g2pw");
    assert_eq!(phonemizer, PhonemizerConfig::Pinyin { model_dir });
    assert!(format!("{phonemizer:?}").starts_with("Pinyin"));
    let audio: AudioConfig = serde_json::from_str(r#"{"sample_rate":8}"#).unwrap();
    let inference: InferenceConfig = serde_json::from_str("[1,2,3]").unwrap();
    assert_eq!((audio.sample_rate, inference.length_scale), (8, 2.0));
}
