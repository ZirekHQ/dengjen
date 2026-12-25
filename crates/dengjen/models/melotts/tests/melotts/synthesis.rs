//! Speakers, synthesis parameters, batches and the other model methods.

use crate::audio::{assert_error, echoed, echoed_a, speak, SCALES};
use crate::common::{parameters, speaker, Model, Voice};
use dengjen_tts_core::ErrorCategory::{Inference, InvalidConfiguration, UnsupportedOperation};
use dengjen_tts_core::{CancellationToken, SynthesisConfig};
use dengjen_tts_melotts::MeloSynthesisConfig;
use serde_json::json;
use std::collections::HashMap;

fn model() -> Model {
    Voice::new("echo").load()
}

fn config_values() -> SynthesisConfig {
    parameters(&[
        ("noise_scale", 0.5),
        ("length_scale", 1.5),
        ("noise_scale_w", 0.25),
    ])
}

fn fallback(model: &Model, config: &SynthesisConfig) {
    model.set_fallback_synthesis_config(config).unwrap();
}

#[test]
fn the_audio_is_mono_16_bit_at_the_config_rate() {
    let model = Voice::new("echo")
        .set("audio", json!({"sample_rate": 12345}))
        .load();
    let audio = model.speak_one_sentence("a".to_string()).unwrap();
    for info in [model.audio_output_info().unwrap(), audio.info] {
        let format = (info.sample_rate, info.num_channels, info.sample_width);
        assert_eq!(format, (12345, 1, 2));
    }
}

#[test]
fn a_voice_has_no_language_or_properties_and_cannot_stream() {
    let model = model();
    assert_eq!(model.get_language().unwrap(), None);
    assert_eq!(model.properties().unwrap(), HashMap::new());
    assert!(!model.supports_streaming_output());
    let token = CancellationToken::new();
    let error = model.stream_synthesis("a".to_string(), 45, 3, token);
    let message = "Streaming synthesis is not supported for this model";
    assert_error(&error.err().unwrap(), UnsupportedOperation, message);
}

#[test]
fn rule170_a_melotts_voice_cannot_be_interrupted() {
    let model = model();
    assert!(!model.interrupt());
    assert_eq!(speak(&model, "a"), echoed_a(0, SCALES));
}

#[test]
fn speakers_are_listed_by_id_and_found_by_name() {
    let model = model();
    let expected = HashMap::from([(0, "ann".to_string()), (1, "bob".to_string())]);
    assert_eq!(model.get_speakers().unwrap(), Some(&expected));
    assert_eq!(model.speaker_id_to_name(&1).unwrap(), Some("bob".into()));
    assert_eq!(model.speaker_id_to_name(&2).unwrap(), None);
    assert_eq!(model.speaker_name_to_id("bob").unwrap(), Some(1));
    assert_eq!(model.speaker_name_to_id("eve").unwrap(), None);
}

#[test]
fn a_voice_without_speakers_has_an_empty_list_and_refuses_every_speaker() {
    let model = Voice::new("echo").without("speaker_id_map").load();
    assert_eq!(model.get_speakers().unwrap(), Some(&HashMap::new()));
    let error = model.set_fallback_synthesis_config(&speaker(0));
    let message = "No speaker was found with the given id `0`";
    assert_error(&error.unwrap_err(), InvalidConfiguration, message);
}

#[test]
fn two_names_with_one_id_show_one_of_the_names() {
    let model = Voice::new("echo")
        .set("speaker_id_map", json!({"x": 1, "y": 1}))
        .load();
    let speakers = model.get_speakers().unwrap().unwrap();
    assert_eq!(speakers.len(), 1);
    assert!(["x", "y"].contains(&speakers[&1].as_str()));
}

#[test]
fn rule024_the_default_config_holds_the_voice_config_values() {
    assert_eq!(
        model().get_default_synthesis_config().unwrap(),
        Some(config_values())
    );
    let voice = Voice::new("echo").set("default_speaker_id", json!(1));
    let expected = SynthesisConfig {
        speaker: Some(1),
        ..config_values()
    };
    assert_eq!(
        voice.load().get_default_synthesis_config().unwrap(),
        Some(expected)
    );
}

#[test]
fn rule024_the_fallback_is_none_until_set_and_is_kept_as_given() {
    let model = model();
    assert_eq!(model.get_fallback_synthesis_config().unwrap(), None);
    let given = parameters(&[("length_scale", 2.0), ("extra", 9.0)]);
    fallback(&model, &given);
    assert_eq!(model.get_fallback_synthesis_config().unwrap(), Some(given));
    assert_eq!(
        model.get_default_synthesis_config().unwrap(),
        Some(config_values())
    );
}

#[test]
fn rule024_each_parameter_overrides_on_its_own() {
    let cases = [
        (vec![("noise_scale", 0.125)], [0.125, 1.5, 0.25]),
        (vec![("length_scale", 2.0)], [0.5, 2.0, 0.25]),
        (vec![("noise_scale_w", 0.75)], [0.5, 1.5, 0.75]),
        (vec![("unknown", 7.0)], SCALES),
        (vec![], SCALES),
    ];
    let model = model();
    for (values, scales) in cases {
        fallback(&model, &parameters(&values));
        assert_eq!(speak(&model, "a"), echoed_a(0, scales), "{values:?}");
    }
}

#[test]
fn rule024_scales_are_not_range_checked() {
    let model = model();
    for value in [-1.0, 0.0, 1.0e30, f32::INFINITY] {
        let names = ["noise_scale", "length_scale", "noise_scale_w"];
        fallback(&model, &parameters(&names.map(|name| (name, value))));
        assert_eq!(speak(&model, "a"), echoed_a(0, [value; 3]));
    }
}

#[test]
fn rule024_the_speaker_is_the_override_then_the_config_default_then_zero() {
    assert_eq!(speak(&model(), "a"), echoed_a(0, SCALES));
    let model = Voice::new("echo")
        .set("default_speaker_id", json!(1))
        .load();
    assert_eq!(speak(&model, "a"), echoed_a(1, SCALES));
    fallback(&model, &speaker(0));
    assert_eq!(speak(&model, "a"), echoed_a(0, SCALES));
    fallback(&model, &parameters(&[]));
    assert_eq!(speak(&model, "a"), echoed_a(1, SCALES));
}

#[test]
fn an_unknown_speaker_is_refused_and_the_old_fallback_stays() {
    let model = model();
    fallback(&model, &speaker(1));
    for id in [2, -1] {
        let error = model.set_fallback_synthesis_config(&speaker(id));
        let message = format!("No speaker was found with the given id `{id}`");
        assert_error(&error.unwrap_err(), InvalidConfiguration, &message);
    }
    assert_eq!(speak(&model, "a"), echoed_a(1, SCALES));
}

#[test]
fn the_default_speaker_id_is_not_checked_against_the_speakers() {
    let model = Voice::new("echo")
        .set("default_speaker_id", json!(7))
        .load();
    assert_eq!(speak(&model, "a"), echoed_a(7, SCALES));
    let default = model.get_default_synthesis_config().unwrap().unwrap();
    let error = model.set_fallback_synthesis_config(&default).unwrap_err();
    assert_eq!(error.category(), InvalidConfiguration);
}

#[test]
fn a_batch_gives_the_audio_in_order() {
    let audio = model().speak_batch(vec!["a".into(), String::new(), "b".into()]);
    let samples: Vec<Vec<f32>> = audio
        .unwrap()
        .into_iter()
        .map(|a| a.samples.into_vec())
        .collect();
    let expected = [
        echoed_a(0, SCALES),
        echoed(&[1, 2], &[20; 2], 0, SCALES),
        echoed(&[1, 5, 3, 2], &[20; 4], 0, SCALES),
    ];
    assert_eq!(samples, expected);
}

#[test]
fn an_empty_batch_gives_no_audio() {
    assert!(model().speak_batch(Vec::new()).unwrap().is_empty());
}

#[test]
fn a_batch_with_a_failing_sentence_fails() {
    let phones = json!({"a": [4], "z": [10]});
    let model = Voice::new("fails_on_high_ids")
        .set("phone_id_map", phones)
        .load();
    let error = model.speak_batch(vec!["a".into(), "z".into(), "a".into()]);
    let error = error.err().unwrap();
    assert_eq!(error.category(), Inference, "{error}");
    assert!(error.message().starts_with("MeloTTS inference failed: "));
    assert!(model.speak_one_sentence("a".to_string()).is_ok());
}

#[test]
fn threads_can_share_one_voice() {
    let model = model();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..25 {
                    assert_eq!(speak(&model, "a"), echoed_a(0, SCALES));
                }
            });
        }
    });
}

#[test]
fn a_melo_config_becomes_a_generic_config_with_three_parameters() {
    let melo = MeloSynthesisConfig {
        speaker: Some(3),
        noise_scale: 0.5,
        length_scale: 1.5,
        noise_scale_w: 0.25,
    };
    let expected = SynthesisConfig {
        speaker: Some(3),
        ..config_values()
    };
    assert_eq!(SynthesisConfig::from(&melo), expected);
}

#[test]
fn missing_parameters_become_zero_and_unknown_ones_are_dropped() {
    let melo = MeloSynthesisConfig::from(&parameters(&[("extra", 4.0)]));
    let values = [melo.noise_scale, melo.length_scale, melo.noise_scale_w];
    assert_eq!((melo.speaker, values), (None, [0.0; 3]));
    let melo = MeloSynthesisConfig::from(&SynthesisConfig {
        speaker: Some(2),
        ..config_values()
    });
    let values = [melo.noise_scale, melo.length_scale, melo.noise_scale_w];
    assert_eq!((melo.speaker, values), (Some(2), SCALES));
}
