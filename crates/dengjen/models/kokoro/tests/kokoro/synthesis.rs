//! Voice selection, the network's inputs and outputs, and batches.

use crate::audio::{assert_error, echoed, speak};
use crate::common::{speaker, Model, Voice};
use dengjen_tts_core::{ErrorCategory, SynthesisConfig};
use std::collections::HashMap;

const FAILURE: &str = "Kokoro inference failed: ";

fn two_voices() -> Model {
    Voice::new("echo", &["af_x", "bf_y"]).load()
}

fn high_id_voice() -> Model {
    Voice::new("fails_on_high_ids", &["af_x"])
        .vocab(serde_json::json!({"$": 0, "a": 2, "z": 10}))
        .load()
}

#[test]
fn rule022_the_style_row_counts_both_boundary_tokens() {
    let model = two_voices();
    assert_eq!(
        speak(&model, "ab c"),
        [0.0, 4.0, 1.0, 5.0, 0.0, 4.0, 4.0, 1.0]
    );
    model.set_fallback_synthesis_config(&speaker(1)).unwrap();
    assert_eq!(speak(&model, "a"), [0.0, 2.0, 0.0, 1002.0, 1002.0, 1.0]);
}

#[test]
fn rule169_the_first_voice_is_the_default() {
    let model = two_voices();
    assert_eq!(speak(&model, "a"), echoed(&[2], 0));
    let default = model.get_default_synthesis_config().unwrap().unwrap();
    assert_eq!(default, speaker(0));
    let stored = model.get_fallback_synthesis_config().unwrap().unwrap();
    assert_eq!(stored, SynthesisConfig::default());
}

#[test]
fn rule169_speaker_ids_are_positions_in_the_voice_list() {
    let model = Voice::new("echo", &["bf_y", "af_x"]).load();
    let speakers = model.get_speakers().unwrap().unwrap();
    let names = HashMap::from([(0, "bf_y".to_string()), (1, "af_x".to_string())]);
    assert_eq!(speakers, &names);
    model.set_fallback_synthesis_config(&speaker(1)).unwrap();
    assert_eq!(speak(&model, "a"), echoed(&[2], 1));
}

#[test]
fn rule169_an_omitted_speaker_goes_back_to_the_first_voice() {
    let model = two_voices();
    model.set_fallback_synthesis_config(&speaker(1)).unwrap();
    let omitted = SynthesisConfig::default();
    model.set_fallback_synthesis_config(&omitted).unwrap();
    assert_eq!(speak(&model, "a"), echoed(&[2], 0));
}

fn assert_speaker_refused(id: i64) {
    let model = two_voices();
    model.set_fallback_synthesis_config(&speaker(1)).unwrap();
    let error = model
        .set_fallback_synthesis_config(&speaker(id))
        .unwrap_err();
    let message = format!("No speaker was found with the given id `{id}`");
    assert_error(&error, ErrorCategory::InvalidConfiguration, &message);
    assert_eq!(speak(&model, "a"), echoed(&[2], 1));
    let stored = model.get_fallback_synthesis_config().unwrap().unwrap();
    assert_eq!(stored, speaker(1));
}

#[test]
fn rule169_an_unknown_speaker_is_refused_and_the_old_voice_is_kept() {
    assert_speaker_refused(2);
    assert_speaker_refused(7);
}

#[test]
fn rule169_a_negative_speaker_is_refused() {
    assert_speaker_refused(-1);
}

#[test]
fn rule019_parameters_are_stored_but_the_speed_stays_one() {
    let model = two_voices();
    let parameters = ["speed", "rate", "length_scale"].map(|name| (name.to_string(), 3.0));
    let config = SynthesisConfig {
        speaker: None,
        parameters: HashMap::from(parameters),
    };
    model.set_fallback_synthesis_config(&config).unwrap();
    assert_eq!(model.get_fallback_synthesis_config().unwrap(), Some(config));
    assert_eq!(speak(&model, "a"), echoed(&[2], 0));
}

#[test]
fn rule019_inputs_are_passed_by_position_not_by_name() {
    let model = Voice::new("echo_renamed", &["af_x"]).load();
    assert_eq!(speak(&model, "a"), echoed(&[2], 0));
}

#[test]
fn rule019_the_first_output_is_the_audio() {
    let model = Voice::new("two_outputs", &["af_x"]).load();
    assert_eq!(speak(&model, "a"), [0.25; 4]);
}

#[test]
fn rule019_an_output_that_is_not_float_is_an_inference_error() {
    let model = Voice::new("int_output", &["af_x"]).load();
    let error = model.speak_one_sentence("a".to_string()).unwrap_err();
    assert_eq!(error.category(), ErrorCategory::Inference, "{error}");
    let start = "Failed to extract Kokoro output: ";
    assert!(error.message().starts_with(start), "{error}");
}

#[test]
fn rule019_a_failing_network_is_an_inference_error() {
    let model = high_id_voice();
    let error = model.speak_one_sentence("z".to_string()).unwrap_err();
    assert_eq!(error.category(), ErrorCategory::Inference, "{error}");
    assert!(error.message().starts_with(FAILURE), "{error}");
    assert_eq!(speak(&model, "a"), [0.0, 2.0, 0.0]);
}

#[test]
fn rule019_a_failing_second_piece_fails_the_whole_sentence() {
    let text = format!("{}z", "a".repeat(510));
    let error = high_id_voice().speak_one_sentence(text).unwrap_err();
    assert!(error.message().starts_with(FAILURE), "{error}");
}

#[test]
fn rule019_a_batch_returns_one_audio_per_item_in_order() {
    let batch = ["a", "", "bc"].map(String::from).to_vec();
    let audios = two_voices().speak_batch(batch).unwrap();
    let samples: Vec<_> = audios.into_iter().map(|a| a.into_vec()).collect();
    assert_eq!(
        samples,
        [echoed(&[2], 0), echoed(&[], 0), echoed(&[3, 5], 0)]
    );
}

#[test]
fn rule019_an_empty_batch_returns_nothing() {
    assert!(two_voices().speak_batch(Vec::new()).unwrap().is_empty());
}

#[test]
fn rule019_one_failing_item_fails_the_whole_batch() {
    let batch = ["a", "z", "a"].map(String::from).to_vec();
    let error = high_id_voice().speak_batch(batch).unwrap_err();
    assert_eq!(error.category(), ErrorCategory::Inference, "{error}");
    assert!(error.message().starts_with(FAILURE), "{error}");
}
