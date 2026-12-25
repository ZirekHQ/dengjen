//! The order of the load checks, network errors and network outputs.

use crate::audio::{assert_error, echoed_a, speak, SCALES};
use crate::common::Voice;
use dengjen_tts_core::DengjenError;
use dengjen_tts_core::ErrorCategory::{
    FailedToLoadResource, Inference, InvalidConfiguration, Phonemization,
};
use serde_json::json;

fn assert_network_refused(voice: &Voice) {
    let error = voice.load_error();
    let path = voice.path("model.onnx");
    let start = format!(
        "Failed to load MeloTTS ONNX model at `{}`: ",
        path.display()
    );
    assert_eq!(error.category(), FailedToLoadResource, "{error}");
    assert!(error.message().starts_with(&start), "{error}");
}

fn broken_network(voice: Voice) -> Voice {
    voice.write("model.onnx", b"not a network");
    voice
}

fn empty_pinyin_folder(voice: Voice) -> Voice {
    voice.set("phonemizer", json!({"type": "pinyin", "model_dir": "g2pw"}))
}

#[test]
fn the_config_is_checked_before_the_phonemizer_and_the_network() {
    let voice = broken_network(empty_pinyin_folder(Voice::new("echo")));
    let error = voice.without("audio").load_error();
    assert_eq!(error.category(), InvalidConfiguration, "{error}");
}

#[test]
fn rule089_the_model_path_is_checked_before_the_model_dir() {
    let phonemizer = json!({"type": "pinyin", "model_dir": "../g2pw"});
    let voice = Voice::new("echo")
        .set("phonemizer", phonemizer)
        .set("model_path", json!("../model.onnx"));
    let error = voice.load_error();
    assert!(error.message().starts_with("`model_path`"), "{error}");
}

#[test]
fn the_phonemizer_is_loaded_before_the_network() {
    let voice = broken_network(empty_pinyin_folder(Voice::new("echo")));
    let error = voice.load_error();
    assert_eq!(error.category(), Phonemization, "{error}");
}

#[cfg(not(feature = "pinyin"))]
#[test]
fn a_pinyin_voice_does_not_load_without_the_feature() {
    let error = empty_pinyin_folder(Voice::new("echo")).load_error();
    let message = "MeloTTS pinyin phonemization requires the `pinyin` feature, but it is disabled";
    assert_error(&error, Phonemization, message);
}

#[test]
fn an_espeak_voice_name_is_not_checked_at_load() {
    let phonemizer = json!({"type": "espeak", "voice": "no-such-voice"});
    let model = Voice::new("echo").set("phonemizer", phonemizer).load();
    assert_eq!(speak(&model, "a"), echoed_a(0, SCALES));
}

#[test]
fn a_damaged_or_missing_network_is_refused() {
    assert_network_refused(&broken_network(Voice::new("echo")));
    let voice = Voice::new("echo");
    std::fs::remove_file(voice.path("model.onnx")).unwrap();
    assert_network_refused(&voice);
}

#[test]
fn rule089_missing_separate_weights_are_a_load_error() {
    assert_network_refused(&Voice::new("external_data"));
}

#[test]
fn network_inputs_are_matched_by_name() {
    let model = Voice::new("echo_reordered").load();
    assert_eq!(speak(&model, "a"), echoed_a(0, SCALES));
}

#[test]
fn rule116_the_output_named_y_is_used_even_when_it_is_not_first() {
    let model = Voice::new("extra_output").load();
    assert_eq!(speak(&model, "a"), echoed_a(0, SCALES));
}

fn speak_error(network: &str) -> DengjenError {
    let model = Voice::new(network).load();
    model.speak_one_sentence("a".to_string()).err().unwrap()
}

#[test]
fn rule116_a_network_without_an_output_named_y_fails_when_speaking() {
    let message = "MeloTTS model has no output named `y`";
    assert_error(&speak_error("no_y"), Inference, message);
}

#[test]
fn rule116_an_integer_output_fails_when_speaking() {
    let error = speak_error("int_y");
    assert_eq!(error.category(), Inference, "{error}");
    let start = "Failed to extract MeloTTS output: ";
    assert!(error.message().starts_with(start), "{error}");
}

#[test]
fn a_network_with_other_inputs_fails_when_speaking() {
    let voice = Voice::new("echo");
    let other = crate::common::fixture("g2pw_ignores_mask.onnx");
    std::fs::copy(other, voice.path("model.onnx")).unwrap();
    let error = voice.load().speak_one_sentence("a".to_string());
    let error = error.err().unwrap();
    assert_eq!(error.category(), Inference, "{error}");
    assert!(error.message().starts_with("MeloTTS inference failed: "));
}
