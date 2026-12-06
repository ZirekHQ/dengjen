use super::*;
use dengjen_tts_core::{Audio, AudioInfo as CoreAudioInfo, DengjenAudioResult, Phonemes};
use dengjen_tts_piper::PiperSynthesisConfig;
use std::collections::HashMap as StdHashMap;

struct FakeModel {
    speakers: StdHashMap<i64, String>,
}

impl DengjenModel for FakeModel {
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
        Ok(Some(
            SynthesisConfig::from(&PiperSynthesisConfig::default()),
        ))
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(
            SynthesisConfig::from(&PiperSynthesisConfig::default()),
        ))
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&StdHashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(Some("en-US".to_string()))
    }
    fn supports_streaming_output(&self) -> bool {
        true
    }
}

fn service_with_voice(voice_key: &str, model: FakeModel) -> DengjenGrpcService {
    let service = DengjenGrpcService::new();
    let voice = Voice::new(Arc::new(model)).unwrap();
    service
        .0
        .write()
        .unwrap()
        .insert(voice_key.to_string(), voice);
    service
}

#[test]
fn voice_key_for_path_errors_instead_of_panicking_on_an_unresolvable_path() {
    let result = DengjenGrpcService::voice_key_for_path(std::path::Path::new(
        "/does/not/exist-dengjen-test.json",
    ));
    assert!(matches!(result, Err(DengjenGrpcError::VoiceNotFound(_))));
}

#[test]
fn voice_key_for_path_derives_distinct_keys_for_distinct_files() {
    let dir = std::env::temp_dir().join(format!(
        "dengjen-grpc-voice-key-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("first.json");
    let second = dir.join("second.json");
    std::fs::write(&first, "{}").unwrap();
    std::fs::write(&second, "{}").unwrap();

    let first_key = DengjenGrpcService::voice_key_for_path(&first).unwrap();
    let second_key = DengjenGrpcService::voice_key_for_path(&second).unwrap();

    let _ = std::fs::remove_dir_all(&dir);
    assert_ne!(first_key, second_key);

    assert_eq!(first_key.len(), 16);
}

#[test]
fn load_voice_from_config_reports_voice_not_found_for_a_missing_config_path() {
    let service = DengjenGrpcService::new();
    let result = service.load_voice_from_config(PathBuf::from("/does/not/exist.json"));
    match result {
        Err(DengjenGrpcError::VoiceNotFound(msg)) => {
            assert!(msg.contains("/does/not/exist.json"), "message was: {msg}");
        }
        other => panic!("expected VoiceNotFound, got {other:?}"),
    }
}

#[test]
fn lookup_synth_reports_voice_not_found_for_an_unloaded_voice() {
    let service = DengjenGrpcService::new();
    let result = service.lookup_synth("missing");
    assert!(matches!(result, Err(DengjenGrpcError::VoiceNotFound(_))));
}

#[test]
fn lookup_synth_succeeds_for_a_loaded_voice() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    assert!(service.lookup_synth("v1").is_ok());
}

#[test]
fn register_voice_keeps_the_voice_a_concurrent_load_registered_first() {
    let service = service_with_voice(
        "v1",
        FakeModel {
            speakers: StdHashMap::new(),
        },
    );
    let first = service.lookup_synth("v1").unwrap();
    let second = FakeModel {
        speakers: StdHashMap::new(),
    };
    service
        .register_voice("v1".to_string(), Arc::new(second))
        .unwrap();
    assert!(Arc::ptr_eq(&first, &service.lookup_synth("v1").unwrap()));
}

#[tokio::test]
async fn run_blocking_reports_a_panicking_task_as_an_error() {
    let result: DengjenGrpcResult<()> = run_blocking(|| panic!("boom")).await;
    assert!(matches!(
        result,
        Err(DengjenGrpcError::DengjenError(
            DengjenError::OperationError(_)
        ))
    ));
}

#[tokio::test]
async fn version_rpc_reports_the_linked_espeak_ng_version() {
    let reply = DengjenGrpcService::new()
        .get_dengjen_version(Request::new(grpc::Empty {}))
        .await
        .expect("the version needs no voice")
        .into_inner();

    assert_eq!(reply.version, env!("CARGO_PKG_VERSION"));
    if cfg!(feature = "espeak") {
        assert!(reply.espeak_ng_version.starts_with("1."));
    } else {
        assert_eq!(reply.espeak_ng_version, "");
    }
}

#[tokio::test]
async fn load_voice_rpc_reports_not_found_for_a_missing_config_path() {
    let service = DengjenGrpcService::new();
    let request = Request::new(grpc::VoiceConfigLocation {
        path: "/does/not/exist-dengjen-test.json".to_string(),
    });
    let status = DengjenGrpc::load_voice(&service, request)
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[test]
fn build_synthesis_stream_dispatches_lazy_by_default_and_when_unspecified() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let synth = service.lookup_synth("v1").unwrap();
    for mode in [
        grpc::SynthesisMode::ModeUnspecified,
        grpc::SynthesisMode::ModeLazy,
    ] {
        let stream = build_synthesis_stream(&synth, "hi".to_string(), None, mode, None).unwrap();
        assert!(matches!(stream, SynthesisStream::Lazy(_)));
    }
}

#[test]
fn build_synthesis_stream_dispatches_parallel() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let synth = service.lookup_synth("v1").unwrap();
    let stream = build_synthesis_stream(
        &synth,
        "hi".to_string(),
        None,
        grpc::SynthesisMode::ModeParallel,
        None,
    )
    .unwrap();
    assert!(matches!(stream, SynthesisStream::Parallel(_)));
}

#[test]
fn build_synthesis_stream_dispatches_batched_with_default_batch_size_when_unset() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let synth = service.lookup_synth("v1").unwrap();
    let stream = build_synthesis_stream(
        &synth,
        "hi".to_string(),
        None,
        grpc::SynthesisMode::ModeBatched,
        None,
    )
    .unwrap();
    assert!(matches!(stream, SynthesisStream::Batched(_)));
}

#[test]
fn build_synthesis_stream_rejects_an_explicit_zero_batch_size() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let synth = service.lookup_synth("v1").unwrap();
    let result = build_synthesis_stream(
        &synth,
        "hi".to_string(),
        None,
        grpc::SynthesisMode::ModeBatched,
        Some(0),
    );
    assert!(matches!(
        result,
        Err(DengjenGrpcError::DengjenError(
            DengjenError::InvalidConfiguration(_)
        ))
    ));
}

#[tokio::test]
async fn synthesize_utterance_rejects_an_out_of_range_synthesis_mode() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let request = Request::new(grpc::SynthesisRequest {
        voice_key: "v1".to_string(),
        text: "hi".to_string(),
        prosody: None,
        synthesis_mode: 99,
        batch_size: None,
    });
    let status = service
        .synthesize_utterance(request)
        .await
        .expect_err("an out-of-range synthesis_mode must be rejected");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[test]
fn get_voice_info_reports_speakers_audio_and_language() {
    let mut speakers = StdHashMap::new();
    speakers.insert(1i64, "Alice".to_string());
    let model = FakeModel { speakers };
    let service = service_with_voice("v1", model);
    let voices = service.0.read().unwrap();
    let voice = voices.get("v1").unwrap();
    let info = service
        .build_voice_info("v1".to_string(), voice.model_ref())
        .unwrap();
    assert_eq!(info.voice_key, "v1");
    assert_eq!(info.language.as_deref(), Some("en-US"));
    assert_eq!(info.speakers.get(&1), Some(&"Alice".to_string()));
    assert_eq!(info.supports_streaming_output, Some(true));
    let audio = info.audio.unwrap();
    assert_eq!(audio.sample_rate, 22050);
    assert_eq!(audio.num_channels, 1);
    assert_eq!(audio.sample_width, 2);
}

#[test]
fn get_voice_info_defaults_speaker_name_to_default_when_none_configured() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let voices = service.0.read().unwrap();
    let voice = voices.get("v1").unwrap();
    let info = service
        .build_voice_info("v1".to_string(), voice.model_ref())
        .unwrap();
    assert_eq!(
        info.synthesis_options.unwrap().speaker.as_deref(),
        Some("Default")
    );
}

#[test]
fn drain_stream_into_channel_returns_when_the_receiver_is_already_dropped() {
    let service = service_with_voice(
        "v1",
        FakeModel {
            speakers: StdHashMap::new(),
        },
    );
    let synth = service.lookup_synth("v1").unwrap();
    let stream = build_synthesis_stream(
        &synth,
        "hi".to_string(),
        None,
        grpc::SynthesisMode::ModeBatched,
        Some(1),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel(1);
    drop(rx);

    drain_stream_into_channel(stream, tx, |wav| grpc::SynthesisChunk {
        audio_bytes: wav.as_wave_bytes(),
        real_time_factor: wav.real_time_factor().unwrap_or_default(),
    });
}

fn fake_service(limits: Limits) -> DengjenGrpcService {
    let service = DengjenGrpcService::with_limits(limits);
    let voice = Voice::new(Arc::new(FakeModel {
        speakers: StdHashMap::new(),
    }))
    .unwrap();
    service.0.write().unwrap().insert("v1".to_string(), voice);
    service
}

fn request_with_text(text: &str) -> Request<grpc::SynthesisRequest> {
    Request::new(grpc::SynthesisRequest {
        voice_key: "v1".to_string(),
        text: text.to_string(),
        prosody: None,
        synthesis_mode: grpc::SynthesisMode::ModeLazy as i32,
        batch_size: None,
    })
}

#[tokio::test]
async fn synthesize_utterance_rejects_text_above_the_byte_limit() {
    let service = fake_service(Limits {
        max_text_bytes: 4,
        ..Limits::default()
    });
    let status = service
        .synthesize_utterance(request_with_text("hello"))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn synthesize_utterance_realtime_rejects_text_above_the_byte_limit() {
    let service = fake_service(Limits {
        max_text_bytes: 4,
        ..Limits::default()
    });
    let status = service
        .synthesize_utterance_realtime(request_with_text("hello"))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn synthesize_utterance_realtime_reports_not_found_for_an_unloaded_voice() {
    let service = fake_service(Limits::default());
    let mut request = request_with_text("hi");
    request.get_mut().voice_key = "missing".to_string();
    let status = service
        .synthesize_utterance_realtime(request)
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn synthesize_utterance_realtime_opens_a_stream_for_a_loaded_voice() {
    let service = fake_service(Limits::default());
    let response = service
        .synthesize_utterance_realtime(request_with_text("hi"))
        .await;
    assert!(response.is_ok());
}

#[tokio::test]
async fn synthesize_utterance_is_rejected_when_no_synthesis_slot_is_free() {
    let service = fake_service(Limits {
        max_concurrent_synthesis: 1,
        ..Limits::default()
    });
    let _held = service.acquire_synthesis_permit().unwrap();
    let status = service
        .synthesize_utterance(request_with_text("hi"))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[test]
fn acquire_synthesis_permit_frees_the_slot_when_the_permit_drops() {
    let service = fake_service(Limits {
        max_concurrent_synthesis: 1,
        ..Limits::default()
    });
    let permit = service.acquire_synthesis_permit().unwrap();
    assert!(service.acquire_synthesis_permit().is_err());
    drop(permit);
    assert!(service.acquire_synthesis_permit().is_ok());
}

#[test]
fn register_voice_rejects_a_new_key_once_the_voice_cap_is_reached() {
    let service = fake_service(Limits {
        max_voices: 1,
        ..Limits::default()
    });
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let result = service.register_voice("v2".to_string(), Arc::new(model));
    assert!(matches!(
        result,
        Err(DengjenGrpcError::ResourceExhausted(_))
    ));
}

#[test]
fn register_voice_accepts_an_already_loaded_key_at_the_voice_cap() {
    let service = fake_service(Limits {
        max_voices: 1,
        ..Limits::default()
    });
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    assert!(service
        .register_voice("v1".to_string(), Arc::new(model))
        .is_ok());
}

#[tokio::test]
async fn load_voice_rpc_does_not_reflect_the_requested_path_or_os_error() {
    let service = DengjenGrpcService::new();
    let path = "/does/not/exist-dengjen-secret-name.json";
    let status = DengjenGrpc::load_voice(
        &service,
        Request::new(grpc::VoiceConfigLocation {
            path: path.to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(status.code(), tonic::Code::NotFound);
    assert!(!status.message().contains("secret-name"));
    assert!(!status.message().contains("os error"));
}

#[tokio::test]
async fn load_voice_rpc_reuses_a_voice_already_loaded_for_the_same_config_path() {
    let dir = std::env::temp_dir().join(format!("dengjen_grpc_reuse_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.json");
    std::fs::write(&config, "{}").unwrap();
    let key = DengjenGrpcService::voice_key_for_path(&config).unwrap();
    let service = DengjenGrpcService::new();
    let voice = Voice::new(Arc::new(FakeModel {
        speakers: StdHashMap::new(),
    }))
    .unwrap();
    service.0.write().unwrap().insert(key.clone(), voice);

    let response = DengjenGrpc::load_voice(
        &service,
        Request::new(grpc::VoiceConfigLocation {
            path: config.to_string_lossy().into_owned(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(response.into_inner().voice_key, key);
    assert_eq!(service.0.read().unwrap().len(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

fn fake_voice() -> Voice {
    Voice::new(Arc::new(FakeModel {
        speakers: StdHashMap::new(),
    }))
    .unwrap()
}

async fn load_status(service: &DengjenGrpcService, path: &std::path::Path) -> Status {
    DengjenGrpc::load_voice(
        service,
        Request::new(grpc::VoiceConfigLocation {
            path: path.to_string_lossy().into_owned(),
        }),
    )
    .await
    .unwrap_err()
}

#[tokio::test]
async fn load_voice_rpc_serves_a_config_inside_the_voice_roots() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    std::fs::write(&config, "{}").unwrap();
    let roots = VoiceRoots::from_lookup(|_| dir.path().to_str().map(str::to_owned)).unwrap();
    let key = DengjenGrpcService::voice_key_for_path(&config).unwrap();
    let service = DengjenGrpcService::new().with_voice_roots(roots);
    service.0.write().unwrap().insert(key.clone(), fake_voice());

    let response = DengjenGrpc::load_voice(
        &service,
        Request::new(grpc::VoiceConfigLocation {
            path: config.to_string_lossy().into_owned(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(response.into_inner().voice_key, key);
}

#[tokio::test]
async fn load_voice_rpc_refuses_a_config_outside_the_voice_roots_even_if_it_is_loaded() {
    let (voices, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let outside = other.path().join("config.json");
    std::fs::write(&outside, "{}").unwrap();
    let roots = VoiceRoots::from_lookup(|_| voices.path().to_str().map(str::to_owned)).unwrap();
    let key = DengjenGrpcService::voice_key_for_path(&outside).unwrap();
    let service = DengjenGrpcService::new().with_voice_roots(roots);
    service.0.write().unwrap().insert(key, fake_voice());

    let status = load_status(&service, &outside).await;

    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[test]
fn a_dot_dot_path_to_the_same_config_gets_the_same_voice_key() {
    let voices = tempfile::tempdir().unwrap();
    let direct = voices.path().join("voice.json");
    std::fs::write(&direct, "{}").unwrap();
    std::fs::create_dir(voices.path().join("sub")).unwrap();
    let indirect = voices.path().join("sub").join("..").join("voice.json");

    let roots = VoiceRoots::default();
    let (direct_key, _) = DengjenGrpcService::resolve_voice_key(&roots, &direct).unwrap();
    let (indirect_key, _) = DengjenGrpcService::resolve_voice_key(&roots, &indirect).unwrap();

    assert_eq!(indirect_key, direct_key);
}

#[cfg(unix)]
#[test]
fn a_symlinked_config_resolves_to_the_vetted_target_that_gets_loaded() {
    let voices = tempfile::tempdir().unwrap();
    let real = voices.path().join("real.json");
    std::fs::write(&real, "{}").unwrap();
    let link = voices.path().join("link.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let (key, vetted) =
        DengjenGrpcService::resolve_voice_key(&VoiceRoots::default(), &link).unwrap();

    assert_eq!(vetted, real.canonicalize().unwrap());
    assert_eq!(key, DengjenGrpcService::voice_key_of(&vetted));
}

#[tokio::test]
async fn load_voice_rpc_answers_every_refusal_identically() {
    let (voices, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let invalid = voices.path().join("invalid.json");
    std::fs::write(&invalid, "not json").unwrap();
    let oversized = voices.path().join("big.json");
    std::fs::write(
        &oversized,
        vec![b' '; voice_roots::MAX_CONFIG_BYTES as usize + 1],
    )
    .unwrap();
    let outside = other.path().join("config.json");
    std::fs::write(&outside, "{}").unwrap();
    let roots = VoiceRoots::from_lookup(|_| voices.path().to_str().map(str::to_owned)).unwrap();
    let service = DengjenGrpcService::new().with_voice_roots(roots);
    let paths = [
        voices.path().join("missing.json"),
        voices.path().to_path_buf(),
        invalid,
        oversized,
        outside,
    ];

    let mut answers = Vec::new();
    for path in &paths {
        let status = load_status(&service, path).await;
        answers.push((status.code(), status.message().to_owned()));
    }

    assert!(
        answers.windows(2).all(|pair| pair[0] == pair[1]),
        "{answers:?}"
    );
    assert_eq!(answers[0].1, "The voice could not be loaded");
}

#[tokio::test]
async fn get_voice_info_returns_the_descriptor_of_a_loaded_voice() {
    let service = fake_service(Limits::default());
    let info = service
        .get_voice_info(Request::new(grpc::VoiceRef {
            voice_key: "v1".to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info.voice_key, "v1");
    assert_eq!(info.audio.unwrap().sample_rate, 22050);
}

#[tokio::test]
async fn get_voice_info_reports_not_found_for_an_unloaded_voice() {
    let service = fake_service(Limits::default());
    let status = service
        .get_voice_info(Request::new(grpc::VoiceRef {
            voice_key: "missing".to_string(),
        }))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn set_synthesis_options_requires_the_options_payload() {
    let service = fake_service(Limits::default());
    let status = service
        .set_synthesis_options(Request::new(grpc::VoiceSynthesisSettings {
            voice_key: "v1".to_string(),
            synthesis_options: None,
        }))
        .await
        .unwrap_err();
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn set_synthesis_options_accepts_options_for_a_loaded_voice() {
    let service = fake_service(Limits::default());
    let options = grpc::SynthesisSettings {
        speaker: None,
        length_scale: Some(1.2),
        noise_scale: None,
        noise_w: None,
        parameters: StdHashMap::new(),
    };
    let result = service
        .set_synthesis_options(Request::new(grpc::VoiceSynthesisSettings {
            voice_key: "v1".to_string(),
            synthesis_options: Some(options),
        }))
        .await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn synthesize_utterance_rejects_an_explicit_zero_batch_size() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let request = Request::new(grpc::SynthesisRequest {
        voice_key: "v1".to_string(),
        text: "hi".to_string(),
        prosody: None,
        synthesis_mode: grpc::SynthesisMode::ModeBatched as i32,
        batch_size: Some(0),
    });

    let status = service
        .synthesize_utterance(request)
        .await
        .expect_err("an explicit zero batch_size must be rejected for ModeBatched");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn synthesize_utterance_ignores_batch_size_for_non_batched_modes() {
    let model = FakeModel {
        speakers: StdHashMap::new(),
    };
    let service = service_with_voice("v1", model);
    let request = Request::new(grpc::SynthesisRequest {
        voice_key: "v1".to_string(),
        text: "hi".to_string(),
        prosody: None,
        synthesis_mode: grpc::SynthesisMode::ModeLazy as i32,
        batch_size: Some(0),
    });

    let result = service.synthesize_utterance(request).await;
    assert!(
        result.is_ok(),
        "non-batched modes must ignore batch_size entirely, zero or otherwise"
    );
}
