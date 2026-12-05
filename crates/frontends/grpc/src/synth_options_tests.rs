use super::*;
use dengjen_tts_core::{Audio, AudioInfo as CoreAudioInfo, DengjenAudioResult, Phonemes};
use dengjen_tts_piper::PiperSynthesisConfig;
use std::collections::HashMap as StdHashMap;
use std::sync::Mutex as StdMutex;

struct ConfigurableModel {
    speakers: StdHashMap<i64, String>,
    config: StdMutex<SynthesisConfig>,
}

impl DengjenModel for ConfigurableModel {
    fn audio_output_info(&self) -> DengjenResult<CoreAudioInfo> {
        Ok(CoreAudioInfo {
            sample_rate: 22050,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Ok(Audio::new(Default::default(), 22050, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(self.config.lock().unwrap().clone()))
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(self.config.lock().unwrap().clone()))
    }
    fn set_fallback_synthesis_config(&self, c: &SynthesisConfig) -> DengjenResult<()> {
        *self.config.lock().unwrap() = c.clone();
        Ok(())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&StdHashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
}

fn service_with_voice(voice_key: &str, model: ConfigurableModel) -> DengjenGrpcService {
    let service = DengjenGrpcService::new();
    let voice = Voice::new(Arc::new(model)).unwrap();
    service
        .0
        .write()
        .unwrap()
        .insert(voice_key.to_string(), voice);
    service
}

struct ConfiglessModel {
    speakers: StdHashMap<i64, String>,
}

impl DengjenModel for ConfiglessModel {
    fn audio_output_info(&self) -> DengjenResult<CoreAudioInfo> {
        Ok(CoreAudioInfo {
            sample_rate: 24000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Ok(Audio::new(Default::default(), 24000, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&StdHashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
}

#[test]
fn synth_options_from_default_config_tolerates_a_backend_with_no_synthesis_config() {
    let model = ConfiglessModel {
        speakers: StdHashMap::new(),
    };
    let opts = DengjenGrpcService::synth_options_from_default_config(&model).unwrap();
    assert_eq!(opts.speaker.as_deref(), Some("Default"));
    assert_eq!(opts.length_scale, None);
    assert_eq!(opts.noise_scale, None);
    assert_eq!(opts.noise_w, None);
    assert!(opts.parameters.is_empty());
}

#[test]
fn synth_options_omit_piper_scales_for_a_config_without_them() {
    let model = ConfiglessModel {
        speakers: StdHashMap::from([(0i64, "Narrator".to_string())]),
    };
    let config = SynthesisConfig {
        speaker: Some(0),
        parameters: StdHashMap::new(),
    };
    let opts =
        DengjenGrpcService::synth_options_from_synthesis_config(&model, &config, || Ok(None))
            .unwrap();
    assert_eq!(opts.speaker.as_deref(), Some("Narrator"));
    assert_eq!(opts.length_scale, None);
    assert_eq!(opts.noise_scale, None);
    assert_eq!(opts.noise_w, None);
}

#[test]
fn synth_options_from_model_tolerates_a_backend_with_no_synthesis_config() {
    let mut speakers = StdHashMap::new();
    speakers.insert(0i64, "Narrator".to_string());
    let model = ConfiglessModel { speakers };
    let opts = DengjenGrpcService::synth_options_from_model(&model).unwrap();
    assert_eq!(opts.speaker.as_deref(), Some("Narrator"));
    assert_eq!(opts.length_scale, None);
    assert_eq!(opts.noise_scale, None);
    assert_eq!(opts.noise_w, None);
    assert!(opts.parameters.is_empty());
}

#[test]
fn build_voice_info_tolerates_a_backend_with_no_synthesis_config() {
    let model = ConfiglessModel {
        speakers: StdHashMap::new(),
    };
    let service = DengjenGrpcService::new();
    let voice = Voice::new(Arc::new(model)).unwrap();
    let info = service
        .build_voice_info("v1".to_string(), voice.model_ref())
        .unwrap();
    let opts = info.synthesis_options.unwrap();
    assert_eq!(opts.speaker.as_deref(), Some("Default"));
    assert_eq!(opts.length_scale, None);
}

#[test]
fn lookup_synth_options_reports_voice_not_found_for_an_unloaded_voice() {
    let service = DengjenGrpcService::new();
    assert!(matches!(
        service.lookup_synth_options("missing"),
        Err(DengjenGrpcError::VoiceNotFound(_))
    ));
}

#[test]
fn apply_synth_options_reports_voice_not_found_for_an_unloaded_voice() {
    let service = DengjenGrpcService::new();
    let opts = grpc::SynthesisSettings {
        speaker: None,
        length_scale: None,
        noise_scale: None,
        noise_w: None,
        parameters: StdHashMap::new(),
    };
    assert!(matches!(
        service.apply_synth_options("missing", opts),
        Err(DengjenGrpcError::VoiceNotFound(_))
    ));
}

#[test]
fn lookup_synth_options_reads_the_models_fallback_config_defaulting_speaker_to_id_zero() {
    let mut speakers = StdHashMap::new();
    speakers.insert(0i64, "Narrator".to_string());
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: None,
            noise_scale: 0.5,
            length_scale: 1.0,
            noise_w: 0.2,
        })),
    };
    let service = service_with_voice("v1", model);
    let opts = service.lookup_synth_options("v1").unwrap();
    assert_eq!(opts.speaker.as_deref(), Some("Narrator"));
    assert_eq!(opts.noise_scale, Some(0.5));
    assert_eq!(opts.length_scale, Some(1.0));
    assert_eq!(opts.noise_w, Some(0.2));
}

#[test]
fn apply_synth_options_updates_only_the_provided_fields_and_persists_them() {
    let mut speakers = StdHashMap::new();
    speakers.insert(0i64, "Narrator".to_string());
    speakers.insert(7i64, "Robot".to_string());
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: Some(0),
            noise_scale: 0.5,
            length_scale: 1.0,
            noise_w: 0.2,
        })),
    };
    let service = service_with_voice("v1", model);

    let update = grpc::SynthesisSettings {
        speaker: Some("Robot".to_string()),
        length_scale: Some(2.0),
        noise_scale: None,
        noise_w: None,
        parameters: StdHashMap::new(),
    };
    let result = service.apply_synth_options("v1", update).unwrap();
    assert_eq!(result.speaker.as_deref(), Some("Robot"));
    assert_eq!(result.length_scale, Some(2.0));
    assert_eq!(
        result.noise_scale,
        Some(0.5),
        "unset field must be left unchanged"
    );
    assert_eq!(
        result.noise_w,
        Some(0.2),
        "unset field must be left unchanged"
    );

    let persisted = service.lookup_synth_options("v1").unwrap();
    assert_eq!(
        persisted.speaker.as_deref(),
        Some("Robot"),
        "change must persist on the model"
    );
}

#[test]
fn apply_synth_options_ignores_an_unknown_speaker_name() {
    let mut speakers = StdHashMap::new();
    speakers.insert(0i64, "Narrator".to_string());
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: Some(0),
            noise_scale: 0.5,
            length_scale: 1.0,
            noise_w: 0.2,
        })),
    };
    let service = service_with_voice("v1", model);
    let update = grpc::SynthesisSettings {
        speaker: Some("NoSuchSpeaker".to_string()),
        length_scale: None,
        noise_scale: None,
        noise_w: None,
        parameters: StdHashMap::new(),
    };
    let result = service.apply_synth_options("v1", update).unwrap();
    assert_eq!(
        result.speaker.as_deref(),
        Some("Narrator"),
        "unknown speaker name must leave the current speaker unchanged"
    );
}

#[test]
fn apply_synth_options_merges_generic_parameters_the_named_fields_dont_cover() {
    let speakers = StdHashMap::from([(0i64, "alice".to_string())]);
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: Some(0),
            noise_scale: 0.667,
            length_scale: 1.0,
            noise_w: 0.8,
        })),
    };
    let service = service_with_voice("v1", model);
    let mut parameters = StdHashMap::new();
    parameters.insert("length_scale".to_string(), 2.5);
    let update = grpc::SynthesisSettings {
        speaker: None,
        length_scale: None,
        noise_scale: None,
        noise_w: None,
        parameters,
    };
    let result = service.apply_synth_options("v1", update).unwrap();
    assert_eq!(result.length_scale, Some(2.5));
}

#[test]
fn apply_synth_options_prefers_the_named_field_over_a_conflicting_parameters_key() {
    let speakers = StdHashMap::from([(0i64, "alice".to_string())]);
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: Some(0),
            noise_scale: 0.667,
            length_scale: 1.0,
            noise_w: 0.8,
        })),
    };
    let service = service_with_voice("v1", model);
    let mut parameters = StdHashMap::new();
    parameters.insert("length_scale".to_string(), 9.9);
    let update = grpc::SynthesisSettings {
        speaker: None,
        length_scale: Some(3.0),
        noise_scale: None,
        noise_w: None,
        parameters,
    };
    let result = service.apply_synth_options("v1", update).unwrap();
    assert_eq!(result.length_scale, Some(3.0));
}

#[test]
fn lookup_synth_options_echoes_back_a_generic_parameter_not_covered_by_a_named_field() {
    let speakers = StdHashMap::from([(0i64, "alice".to_string())]);
    let mut config = SynthesisConfig::from(&PiperSynthesisConfig {
        speaker: Some(0),
        noise_scale: 0.667,
        length_scale: 1.0,
        noise_w: 0.8,
    });
    config.parameters.insert("custom_knob".to_string(), 1.25);
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(config),
    };
    let service = service_with_voice("v1", model);
    let opts = service.lookup_synth_options("v1").unwrap();
    assert_eq!(opts.parameters.get("custom_knob"), Some(&1.25));
}

#[test]
fn lookup_synth_options_does_not_duplicate_named_fields_inside_the_parameters_map() {
    let speakers = StdHashMap::from([(0i64, "alice".to_string())]);
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: Some(0),
            noise_scale: 0.667,
            length_scale: 1.0,
            noise_w: 0.8,
        })),
    };
    let service = service_with_voice("v1", model);
    let opts = service.lookup_synth_options("v1").unwrap();
    assert!(
        opts.parameters.is_empty(),
        "the 3 named-field keys must not also appear in the generic map: {:?}",
        opts.parameters
    );
}

#[test]
fn apply_synth_options_preserves_a_previously_set_generic_key_across_a_later_named_field_update() {
    let speakers = StdHashMap::from([(0i64, "alice".to_string())]);
    let model = ConfigurableModel {
        speakers,
        config: StdMutex::new(SynthesisConfig::from(&PiperSynthesisConfig {
            speaker: Some(0),
            noise_scale: 0.667,
            length_scale: 1.0,
            noise_w: 0.8,
        })),
    };
    let service = service_with_voice("v1", model);

    let mut first_parameters = StdHashMap::new();
    first_parameters.insert("custom_knob".to_string(), 1.25);
    service
        .apply_synth_options(
            "v1",
            grpc::SynthesisSettings {
                speaker: None,
                length_scale: None,
                noise_scale: None,
                noise_w: None,
                parameters: first_parameters,
            },
        )
        .unwrap();

    let result = service
        .apply_synth_options(
            "v1",
            grpc::SynthesisSettings {
                speaker: None,
                length_scale: Some(2.0),
                noise_scale: None,
                noise_w: None,
                parameters: StdHashMap::new(),
            },
        )
        .unwrap();
    assert_eq!(result.length_scale, Some(2.0));
    assert_eq!(
        result.parameters.get("custom_knob"),
        Some(&1.25),
        "a generic key set by a prior call must survive a later call that doesn't touch it"
    );
}

#[test]
fn set_synthesis_options_no_ops_cleanly_for_a_backend_with_no_synthesis_config() {
    let model = ConfiglessModel {
        speakers: StdHashMap::from([(0i64, "Narrator".to_string())]),
    };
    let service = DengjenGrpcService::new();
    let voice = Voice::new(Arc::new(model)).unwrap();
    service.0.write().unwrap().insert("v1".to_string(), voice);
    let result = service.apply_synth_options(
        "v1",
        grpc::SynthesisSettings {
            speaker: None,
            length_scale: None,
            noise_scale: None,
            noise_w: None,
            parameters: StdHashMap::new(),
        },
    );
    assert!(
        result.is_ok(),
        "SetSynthesisOptions on a configless backend must no-op, not error: {result:?}"
    );
}
