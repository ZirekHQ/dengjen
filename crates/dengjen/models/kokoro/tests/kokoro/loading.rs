//! The order of the load checks, the vocabulary checks and the audio format.

use crate::audio::{assert_error, speak};
use crate::common::{fixture, Voice};
use dengjen_tts_core::{DengjenError, DengjenModel, ErrorCategory::FailedToLoadResource};
use serde_json::json;

fn assert_starts(error: &DengjenError, start: &str) {
    assert_eq!(error.category(), FailedToLoadResource, "{error}");
    assert!(error.message().starts_with(start), "{error}");
}

fn network_error_start(voice: &Voice) -> String {
    let path = voice.path("model.onnx");
    format!("Failed to load Kokoro ONNX model at `{}`: ", path.display())
}

fn broken_everywhere() -> Voice {
    let voice = Voice::new("echo", &["af_x"]);
    voice.write("model.onnx", b"not a network");
    voice.write("tokenizer.json", b"not json");
    voice.write("voices/af_x.bin", b"short");
    voice
}

#[test]
fn rule109_the_config_is_checked_before_the_network() {
    let voice = broken_everywhere().set("model_type", json!("piper"));
    assert_starts(&voice.load_error(), "Expected model_type");
}

#[test]
fn rule109_the_network_is_checked_before_the_vocabulary() {
    let voice = broken_everywhere();
    assert_starts(&voice.load_error(), &network_error_start(&voice));
}

#[test]
fn rule109_the_vocabulary_is_checked_before_the_styles() {
    let voice = Voice::new("echo", &["af_x"]);
    voice.write("tokenizer.json", b"not json");
    voice.write("voices/af_x.bin", b"short");
    assert_starts(&voice.load_error(), "Failed to parse Kokoro vocab");
}

#[test]
fn rule109_the_vocabulary_is_checked_before_the_empty_voice_list() {
    let voice = Voice::new("echo", &[]).vocab(json!({"a": 1}));
    assert_starts(&voice.load_error(), "BOS token `$` not found");
}

#[test]
fn rule109_an_empty_voice_list_is_refused_last() {
    let error = Voice::new("echo", &[]).load_error();
    assert_error(&error, FailedToLoadResource, "No voices in config");
}

#[test]
fn rule109_a_damaged_network_is_refused() {
    let voice = Voice::new("echo", &["af_x"]);
    voice.write("model.onnx", b"not a network");
    assert_starts(&voice.load_error(), &network_error_start(&voice));
}

#[test]
fn rule109_a_missing_network_is_refused() {
    let voice = Voice::new("echo", &["af_x"]);
    std::fs::remove_file(voice.path("model.onnx")).unwrap();
    assert_starts(&voice.load_error(), &network_error_start(&voice));
}

#[test]
fn rule089_missing_separate_weights_are_a_load_error() {
    assert_separate_weights_refused(&Voice::new("external_data", &["af_x"]));
}

#[test]
fn rule089_a_network_with_weights_in_a_separate_file_is_refused() {
    let voice = Voice::new("external_data", &["af_x"]);
    let weights = "external_weights.data";
    std::fs::copy(fixture(weights), voice.path(weights)).unwrap();
    assert_separate_weights_refused(&voice);
}

fn assert_separate_weights_refused(voice: &Voice) {
    let error = voice.load_error();
    assert_starts(&error, &network_error_start(voice));
    assert!(error.message().contains("export it as one file"), "{error}");
}

fn assert_directory_refused(relative: &str) {
    let voice = Voice::new("echo", &["af_x"]);
    std::fs::remove_file(voice.path(relative)).unwrap();
    std::fs::create_dir(voice.path(relative)).unwrap();
    let error = voice.load_error();
    assert_eq!(error.category(), FailedToLoadResource, "{error}");
}

#[test]
fn rule109_a_style_path_that_is_a_directory_is_refused() {
    assert_directory_refused("voices/af_x.bin");
}

#[test]
fn rule109_a_vocabulary_path_that_is_a_directory_is_refused() {
    assert_directory_refused("tokenizer.json");
}

fn vocab_path(voice: &Voice) -> String {
    voice.path("tokenizer.json").display().to_string()
}

#[test]
fn rule109_a_missing_vocabulary_is_refused() {
    let voice = Voice::new("echo", &["af_x"]);
    std::fs::remove_file(voice.path("tokenizer.json")).unwrap();
    let start = format!("Failed to open Kokoro vocab at `{}`: ", vocab_path(&voice));
    assert_starts(&voice.load_error(), &start);
}

#[test]
fn rule109_a_vocabulary_that_is_not_json_is_refused() {
    let voice = Voice::new("echo", &["af_x"]);
    voice.write("tokenizer.json", b"{");
    let start = format!("Failed to parse Kokoro vocab at `{}`: ", vocab_path(&voice));
    assert_starts(&voice.load_error(), &start);
}

#[test]
fn rule109_a_vocabulary_without_a_model_vocab_object_is_refused() {
    for text in [
        "{}",
        "[]",
        r#"{"model":{}}"#,
        r#"{"vocab":{"$":0}}"#,
        r#"{"model":{"vocab":["$"]}}"#,
    ] {
        let voice = Voice::new("echo", &["af_x"]);
        voice.write("tokenizer.json", text.as_bytes());
        let message = format!("No `model.vocab` object found in `{}`", vocab_path(&voice));
        assert_error(&voice.load_error(), FailedToLoadResource, &message);
    }
}

#[test]
fn rule109_a_vocabulary_id_that_is_not_an_integer_is_refused() {
    for id in [json!("2"), json!(2.5), json!(null)] {
        let voice = Voice::new("echo", &["af_x"]).vocab(json!({"$": 0, "a": id}));
        let path = vocab_path(&voice);
        let message = format!("Vocab entry `a` has a non-integer id in `{path}`");
        assert_error(&voice.load_error(), FailedToLoadResource, &message);
    }
}

#[test]
fn rule109_a_vocabulary_without_a_dollar_token_is_refused() {
    let voice = Voice::new("echo", &["af_x"]).vocab(json!({"a": 2}));
    let message = format!("BOS token `$` not found in vocab `{}`", vocab_path(&voice));
    assert_error(&voice.load_error(), FailedToLoadResource, &message);
}

#[test]
fn rule109_from_config_takes_files_from_unrelated_folders() {
    let [network, styles, vocab] = [(); 3].map(|()| Voice::new("echo", &["af_x"]));
    let config = dengjen_tts_kokoro::KokoroVoiceConfig {
        model_path: network.path("model.onnx"),
        voices_dir: styles.path("voices"),
        vocab_path: vocab.path("tokenizer.json"),
        sample_rate: 8000,
        voices: vec!["af_x".to_string()],
    };
    let model = dengjen_tts_kokoro::KokoroModel::from_config(config).unwrap();
    let audio = model.speak_one_sentence("a".to_string()).unwrap();
    assert_eq!(audio.info.sample_rate, 8000);
}

#[test]
fn rule079_the_config_sample_rate_reaches_the_audio_and_its_info() {
    let model = Voice::new("echo", &["af_x"])
        .set("sample_rate", json!(12345))
        .load();
    let info = model.audio_output_info().unwrap();
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (12345, 1, 2)
    );
    let audio = model.speak_one_sentence("a".to_string()).unwrap();
    let info = audio.info;
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (12345, 1, 2)
    );
    assert_eq!(speak(&model, "a").len(), 6);
}
