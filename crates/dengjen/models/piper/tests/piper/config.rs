use crate::common::{self, Voice};
use dengjen_tts_core::ErrorCategory;
use dengjen_tts_piper::synth_config::{LENGTH_SCALE, NOISE_SCALE, NOISE_W};
use dengjen_tts_piper::{ModelConfig, PhonemeType, PiperSynthesisConfig};
use serde_json::json;

fn minimal() -> serde_json::Value {
    json!({
        "audio": {"sample_rate": 16000},
        "inference": {"noise_scale": 0.5, "length_scale": 2.0, "noise_w": 0.25},
        "phoneme_id_map": {"_": [0]}
    })
}

#[test]
fn rule171_a_minimal_config_parses_with_empty_defaults() {
    let config: ModelConfig = serde_json::from_value(minimal()).unwrap();
    assert_eq!(config.audio.sample_rate, 16000);
    assert_eq!(config.audio.quality, None);
    assert_eq!(config.num_speakers, 0);
    assert!(config.speaker_id_map.is_empty());
    assert!(config.language.is_none() && config.key.is_none());
}

#[test]
fn rule171_audio_inference_and_id_map_are_required_and_unknown_keys_ignored() {
    for key in ["audio", "inference", "phoneme_id_map"] {
        let mut value = minimal();
        value.as_object_mut().unwrap().remove(key);
        assert!(
            serde_json::from_value::<ModelConfig>(value).is_err(),
            "{key}"
        );
    }
    let mut value = minimal();
    value["num_symbols"] = json!("not a number");
    assert!(serde_json::from_value::<ModelConfig>(value).is_ok());
}

#[test]
fn rule216_phoneme_types_are_lowercase_names_and_default_to_espeak() {
    let parse = |name: &str| serde_json::from_value::<PhonemeType>(json!(name));
    assert_eq!(PhonemeType::default(), PhonemeType::Espeak);
    assert_eq!(parse("openjtalk").unwrap(), PhonemeType::Openjtalk);
    assert_eq!(parse("kurmanji").unwrap(), PhonemeType::Kurmanji);
    assert!(parse("Espeak").is_err());
}

#[test]
fn an_unsupported_phoneme_type_is_named_in_the_error() {
    let mut value = minimal();
    value["phoneme_type"] = json!("rules");
    let error = serde_json::from_value::<ModelConfig>(value).err().unwrap();
    assert_eq!(
        error.to_string(),
        "the voice needs the phoneme type `rules`, which Dengjen does not support"
    );
}

#[test]
fn every_listed_phoneme_type_name_parses_to_a_different_type() {
    let parsed: Vec<PhonemeType> = PhonemeType::names()
        .map(|name| serde_json::from_value(json!(name)).unwrap())
        .collect();
    assert_eq!(parsed.len(), 7);
    assert!((1..parsed.len()).all(|i| !parsed[..i].contains(&parsed[i])));
}

#[test]
fn rule033_the_synthesis_constant_names_and_type_defaults() {
    assert_eq!(
        [NOISE_SCALE, LENGTH_SCALE, NOISE_W],
        ["noise_scale", "length_scale", "noise_w"]
    );
    let config = PiperSynthesisConfig::default();
    assert_eq!(config.speaker, None);
    assert_eq!(
        [config.noise_scale, config.length_scale, config.noise_w],
        [0.0; 3]
    );
}

#[test]
fn rule033_default_and_current_synthesis_config_come_from_the_voice() {
    let model = Voice::one_shot("echo_basic").load();
    let default = model.get_default_synthesis_config().unwrap().unwrap();
    let current = model.get_fallback_synthesis_config().unwrap().unwrap();
    for config in [default, current] {
        assert_eq!(config.speaker, None);
        assert_eq!(config.parameters.len(), 3);
        assert_eq!(config.parameters[NOISE_SCALE], 0.5);
        assert_eq!(config.parameters[LENGTH_SCALE], 2.0);
        assert_eq!(config.parameters[NOISE_W], 0.25);
    }
}

#[test]
fn rule025_a_multi_speaker_default_names_a_speaker_but_the_current_one_does_not() {
    let model = Voice::one_shot("echo_sid")
        .set("num_speakers", json!(2))
        .set("speaker_id_map", json!({"x": 0, "y": 1}))
        .set("default_speaker_id", json!(1))
        .load();
    let default = model.get_default_synthesis_config().unwrap().unwrap();
    let current = model.get_fallback_synthesis_config().unwrap().unwrap();
    assert_eq!((default.speaker, current.speaker), (Some(1), None));
    assert_eq!(model.speaker_name_to_id("y").unwrap(), Some(1));
    assert_eq!(model.speaker_name_to_id("q").unwrap(), None);
    assert_eq!(model.speaker_id_to_name(&0).unwrap(), Some("x".into()));
}

#[test]
fn rule171_reports_language_quality_and_audio_format() {
    let model = Voice::one_shot("echo_basic").load();
    let info = model.audio_output_info().unwrap();
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (22050, 1, 2)
    );
    assert_eq!(model.get_language().unwrap(), Some("en-us".into()));
    assert_eq!(model.properties().unwrap()["quality"], "unknown");
    assert!(model.get_speakers().unwrap().unwrap().is_empty());
}

#[test]
fn rule171_language_code_and_quality_override_the_fallbacks() {
    let model = Voice::one_shot("echo_basic")
        .set("language", json!({"code": "ku_TR"}))
        .set("audio", json!({"sample_rate": 16000, "quality": "low"}))
        .load();
    assert_eq!(model.get_language().unwrap(), Some("ku_TR".into()));
    assert_eq!(model.properties().unwrap()["quality"], "low");
    let audio = model.speak_one_sentence("a".into()).unwrap();
    assert_eq!(audio.info.sample_rate, 16000);
}

#[test]
fn rule171_missing_and_malformed_configs_fail_to_load_as_resources() {
    let voice = Voice::one_shot("echo_basic");
    let missing = common::load_error(&voice.dir.path().join("none.onnx.json"));
    let part = "Failed to load model config";
    common::assert_error(&missing, ErrorCategory::FailedToLoadResource, part);
    let path = voice.dir.path().join("voice.onnx.json");
    std::fs::write(&path, "{").unwrap();
    let broken = common::load_error(&path);
    let part = "Failed to parse model config";
    common::assert_error(&broken, ErrorCategory::FailedToLoadResource, part);
}

#[test]
fn rule216_a_text_voice_named_ku_is_not_rerouted_to_kurmanji() {
    let model = Voice::one_shot("echo_basic")
        .set("espeak", json!({"voice": "ku"}))
        .load();
    let sentences = model.phonemize_text("Silav 5").unwrap().to_vec();
    assert_eq!(sentences, ["Silav 5"]);
}

#[cfg(feature = "kurmanji")]
#[test]
fn rule216_an_espeak_ku_voice_uses_the_kurmanji_phonemizer() {
    let sentences = |phoneme_type: &str| {
        let voice = Voice::one_shot("echo_basic")
            .set("espeak", json!({"voice": "ku"}))
            .set("phoneme_type", json!(phoneme_type));
        voice.load().phonemize_text("Silav").unwrap().to_vec()
    };
    assert_eq!(sentences("espeak"), sentences("kurmanji"));
}
