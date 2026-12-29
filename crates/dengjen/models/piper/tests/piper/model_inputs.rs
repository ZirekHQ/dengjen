use crate::common::{self, assert_error, speak, Voice};
use dengjen_tts_core::{ErrorCategory, SynthesisConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use tracing_test::traced_test;

/// `input_lengths`, the ids of "ab", then the voice's `[noise_scale, length_scale, noise_w]`.
const AB: [f32; 11] = [7.0, 1.0, 3.0, 4.0, 3.0, 5.0, 3.0, 2.0, 0.5, 2.0, 0.25];

fn ab_then(extra: &[f32]) -> Vec<f32> {
    [&AB[..], extra].concat()
}

fn last(model: &str, key: &str, value: Value) -> f32 {
    let voice = Voice::one_shot(model).set(key, value);
    *speak(&voice.load(), "ab").last().unwrap()
}

fn speakers(voice: Voice) -> Voice {
    voice
        .set("num_speakers", json!(3))
        .set("speaker_id_map", json!({"x": 0, "y": 1, "z": 2}))
}

fn overrides(speaker: Option<i64>, parameters: &[(&str, f32)]) -> SynthesisConfig {
    let parameters: HashMap<String, f32> = parameters
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect();
    SynthesisConfig {
        speaker,
        parameters,
    }
}

#[test]
fn rule033_sends_ids_length_and_scales_in_noise_length_noisew_order() {
    let model = Voice::one_shot("echo_basic").load();
    assert_eq!(speak(&model, "ab"), AB);
}

#[test]
fn rule111_named_inputs_are_matched_by_name_not_position() {
    let model = Voice::one_shot("echo_reordered").load();
    assert_eq!(speak(&model, "ab"), AB);
}

#[test]
fn rule002_a_batch_runs_each_sentence_on_its_own() {
    let model = Voice::one_shot("echo_basic").load();
    let audios = model.speak_batch(vec!["ab".into(), "".into()]).unwrap();
    let samples: Vec<_> = audios.into_iter().map(|a| a.samples.into_vec()).collect();
    assert_eq!(samples[0], AB);
    assert_eq!(samples[1], [3.0, 1.0, 3.0, 2.0, 0.5, 2.0, 0.25]);
}

#[test]
fn rule033_an_applied_override_reaches_the_model() {
    let model = Voice::one_shot("echo_basic").load();
    let new = overrides(
        None,
        &[
            ("noise_scale", 0.125),
            ("length_scale", 4.0),
            ("noise_w", 8.0),
        ],
    );
    model.set_fallback_synthesis_config(&new).unwrap();
    assert_eq!(speak(&model, "ab")[8..], [0.125, 4.0, 8.0]);
}

#[test]
fn rule033_a_partial_override_resets_other_values_to_global_constants() {
    let model = Voice::one_shot("echo_basic").load();
    let new = overrides(None, &[("noise_scale", 0.125)]);
    model.set_fallback_synthesis_config(&new).unwrap();
    assert_eq!(speak(&model, "ab")[8..], [0.125, 1.0, 0.8]);
    model
        .set_fallback_synthesis_config(&overrides(None, &[]))
        .unwrap();
    assert_eq!(speak(&model, "ab")[8..], [0.667, 1.0, 0.8]);
}

#[test]
fn rule033_scales_are_not_range_checked() {
    let model = Voice::one_shot("echo_basic").load();
    let new = overrides(
        None,
        &[
            ("noise_scale", -1.0),
            ("length_scale", 0.0),
            ("noise_w", 1e6),
        ],
    );
    model.set_fallback_synthesis_config(&new).unwrap();
    assert_eq!(speak(&model, "ab")[8..], [-1.0, 0.0, 1e6]);
}

#[test]
fn rule025_a_single_speaker_graph_with_sid_gets_the_default_speaker() {
    assert_eq!(last("echo_sid", "default_speaker_id", json!(null)), 0.0);
    assert_eq!(last("echo_sid", "default_speaker_id", json!(7)), 7.0);
}

#[test]
fn rule025_a_chosen_speaker_is_sent_and_kept_when_the_next_override_omits_it() {
    let model = speakers(Voice::one_shot("echo_sid")).load();
    assert_eq!(speak(&model, "ab"), ab_then(&[0.0]));
    model
        .set_fallback_synthesis_config(&overrides(Some(2), &[]))
        .unwrap();
    model
        .set_fallback_synthesis_config(&overrides(None, &[]))
        .unwrap();
    assert_eq!(*speak(&model, "ab").last().unwrap(), 2.0);
}

#[test]
fn rule033_an_unknown_speaker_is_refused_and_nothing_changes() {
    let model = speakers(Voice::one_shot("echo_sid")).load();
    let new = overrides(Some(9), &[("noise_scale", 0.125)]);
    let error = model.set_fallback_synthesis_config(&new).unwrap_err();
    let part = "No speaker was found with the given id `9`";
    assert_error(&error, ErrorCategory::InvalidConfiguration, part);
    assert_eq!(speak(&model, "ab"), ab_then(&[0.0]));
}

#[test]
fn rule025_default_speaker_id_is_not_checked_against_the_speaker_table() {
    let voice = speakers(Voice::one_shot("echo_sid")).set("default_speaker_id", json!(9));
    assert_eq!(*speak(&voice.load(), "ab").last().unwrap(), 9.0);
}

fn language_id(code: &str, id_map: Value, piper_plus: Value) -> f32 {
    let voice = Voice::one_shot("echo_lid")
        .set("language", json!({"code": code}))
        .set("language_id_map", id_map)
        .set("piper_plus", piper_plus);
    *speak(&voice.load(), "ab").last().unwrap()
}

#[test]
fn rule025_language_id_comes_from_explicit_id_family_code_then_prefix() {
    let map = json!({"en_US": 5, "en": 3, "germanic": 6, "fr": 4});
    let explicit = json!({"language_id": 8, "language_family": "germanic"});
    assert_eq!(language_id("en_US", map.clone(), explicit), 8.0);
    let family = json!({"language_family": "germanic"});
    assert_eq!(language_id("en_US", map.clone(), family), 6.0);
    assert_eq!(language_id("en_US", map.clone(), json!(null)), 5.0);
    assert_eq!(language_id("en-GB", map.clone(), json!(null)), 3.0);
    assert_eq!(language_id("fr_FR", map, json!(null)), 4.0);
}

#[test]
fn rule025_a_single_unmatched_language_map_entry_gives_id_zero() {
    assert_eq!(language_id("en_US", json!({"ja": 3}), json!(null)), 0.0);
    assert_eq!(language_id("en_US", json!({}), json!(null)), 0.0);
}

#[test]
fn rule025_several_unmatched_languages_are_rejected_at_load() {
    let voice = Voice::one_shot("echo_lid").set("language_id_map", json!({"ja": 3, "zh": 4}));
    let error = voice.load_error();
    let part = "set `piper_plus.language_id`";
    assert_error(&error, ErrorCategory::InvalidConfiguration, part);
}

#[test]
fn rule027_missing_prosody_speaker_embedding_and_mask_are_zeros() {
    let model = Voice::one_shot("echo_full").load();
    let prosody = [0.0; 21];
    let expected = [&AB[..], &[0.0, 0.0], &prosody, &[4.0, 0.0, 0.0]].concat();
    assert_eq!(speak(&model, "ab"), expected);
}

#[traced_test]
#[test]
fn rule027_a_dynamic_embedding_width_is_256_and_a_missing_mask_warns() {
    let model = Voice::one_shot("echo_embedding_dynamic").load();
    assert!(logs_contain("without a mask"));
    assert_eq!(speak(&model, "ab"), ab_then(&[256.0, 0.0]));
}

fn openjtalk_prosody() -> common::Model {
    Voice::one_shot("echo_prosody")
        .set("phoneme_type", json!("openjtalk"))
        .load()
}

#[test]
fn rule027_openjtalk_inline_prosody_is_sent_row_by_row() {
    let output = speak(&openjtalk_prosody(), "ab\t1,2,3;4,5,6;7,8,9;10,11,12");
    let head = [4.0, 1.0, 4.0, 5.0, 2.0, 0.5, 2.0, 0.25];
    let rows: Vec<f32> = (1..=12).map(|n| n as f32).collect();
    assert_eq!(output, [&head[..], &rows].concat());
}

#[test]
fn rule027_prosody_row_count_must_equal_the_token_count() {
    let error = openjtalk_prosody()
        .speak_one_sentence("ab\t1,2,3".to_string())
        .err()
        .unwrap();
    let part = "row count (1) does not match phoneme ID count (4)";
    assert_error(&error, ErrorCategory::Phonemization, part);
}

#[test]
fn rule027_a_malformed_prosody_trailer_is_a_phonemization_error() {
    let model = openjtalk_prosody();
    let error = model.speak_one_sentence("ab\t".to_string()).err().unwrap();
    assert_error(&error, ErrorCategory::Phonemization, "Empty OpenJTalk");
}

#[test]
fn multilingual_language_id_and_inline_prosody_reach_the_network() {
    let map = json!({"ja": 0, "en": 1, "zh": 2, "es": 3, "fr": 4, "pt": 5});
    let lid_model = Voice::one_shot("echo_lid")
        .set("phoneme_type", json!("multilingual"))
        .set("language", json!({"code": "ja-en-zh-es-fr-pt"}))
        .set("language_id_map", map.clone())
        .set("piper_plus", json!({"language_id": 4}))
        .load();
    assert_eq!(*speak(&lid_model, "^_a_$").last().unwrap(), 4.0);

    let ambiguous = Voice::one_shot("echo_lid")
        .set("phoneme_type", json!("multilingual"))
        .set("language", json!({"code": "ja-en-zh-es-fr-pt"}))
        .set("language_id_map", map)
        .load_error();
    assert_error(
        &ambiguous,
        ErrorCategory::InvalidConfiguration,
        "Multilingual Piper-Plus voice config selects no language",
    );

    let prosody_model = Voice::one_shot("echo_prosody")
        .set("phoneme_type", json!("multilingual"))
        .set("language", json!({"code": "en_US"}))
        .load();
    let out = speak(&prosody_model, "^_a_$\t1,2,3;4,5,6;7,8,9;10,11,12;13,14,15");
    let head = [5.0, 1.0, 3.0, 4.0, 3.0, 2.0, 0.5, 2.0, 0.25];
    let rows: Vec<f32> = (1..=15).map(|n| n as f32).collect();
    assert_eq!(out, [&head[..], &rows].concat());
}
