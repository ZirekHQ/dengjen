//! In-process tests of `DengjenGrpcService` with fake models.
mod fakes;

use crate::error::{GrpcError, GrpcResult};
use crate::grpc::{self, dengjen_grpc_server::DengjenGrpc};
use crate::limits::Limits;
use crate::recognition::{RecognitionError, Transcriber};
use crate::service::DengjenGrpcService;
use crate::voices::VoiceStore;
use dengjen_tts_core::{DengjenModel, SynthesisConfig};
use dengjen_voices::{Inventory, Progress, Voice, VoiceResult};
use fakes::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio_stream::StreamExt;
use tonic::{Code, Request};

fn speakers() -> HashMap<i64, String> {
    HashMap::from([(0, "Narrator".to_string()), (1, "Guest".to_string())])
}

fn service(limits: Limits) -> DengjenGrpcService {
    DengjenGrpcService::new(limits)
}

/// Registers `model` under `key` as `LoadVoice` would, skipping the config file and voice roots.
fn register_model(
    service: &DengjenGrpcService,
    key: &str,
    model: Arc<dyn DengjenModel + Send + Sync>,
) -> GrpcResult<grpc::VoiceDescriptor> {
    service.register(key.to_owned(), model)
}

/// Opens the gate when dropped, so a failed assertion cannot leave a blocked worker that
/// stops the runtime from shutting down.
struct OpenOnDrop(Arc<AtomicBool>);

impl Drop for OpenOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn synth_req(key: &str, text: &str) -> Request<grpc::SynthesisRequest> {
    Request::new(grpc::SynthesisRequest {
        voice_key: key.into(),
        text: text.into(),
        ..Default::default()
    })
}

fn configurable() -> ConfigurableModel {
    ConfigurableModel {
        speakers: speakers(),
        config: Mutex::new(SynthesisConfig {
            speaker: Some(0),
            parameters: HashMap::new(),
        }),
    }
}

// ---- voice cap and first registration wins

#[test]
fn rule131_rule186_cap_refuses_new_keys_but_not_a_loaded_one() {
    let svc = service(Limits {
        max_voices: 1,
        ..Limits::default()
    });
    register_model(
        &svc,
        "a",
        Arc::new(FakeModel {
            speakers: speakers(),
        }),
    )
    .unwrap();
    let error = register_model(
        &svc,
        "b",
        Arc::new(FakeModel {
            speakers: speakers(),
        }),
    )
    .unwrap_err();
    assert!(
        matches!(&error, GrpcError::ResourceExhausted(m) if m == "Too many loaded voices; the limit is 1"),
        "{error:?}"
    );
    assert!(register_model(
        &svc,
        "a",
        Arc::new(FakeModel {
            speakers: speakers()
        })
    )
    .is_ok());
}

#[test]
fn rule186_first_registration_wins() {
    let svc = service(Limits::default());
    let first = register_model(
        &svc,
        "k",
        Arc::new(FakeModel {
            speakers: speakers(),
        }),
    )
    .unwrap();
    let second = register_model(
        &svc,
        "k",
        Arc::new(ConfiglessModel {
            speakers: HashMap::new(),
        }),
    )
    .unwrap();
    assert_eq!(first.audio.unwrap().sample_rate, 22050);
    assert_eq!(
        second.audio.unwrap().sample_rate,
        22050,
        "the later model must not replace the first"
    );
}

// ---- descriptor, speaker "Default"

#[tokio::test]
async fn rule244_descriptor_reports_speakers_audio_language_and_default_speaker() {
    let svc = service(Limits::default());
    let d = register_model(
        &svc,
        "k",
        Arc::new(FakeModel {
            speakers: speakers(),
        }),
    )
    .unwrap();
    assert_eq!(d.voice_key, "k");
    assert_eq!(d.language.as_deref(), Some("en-US"));
    assert_eq!(d.speakers, speakers());
    assert_eq!(d.supports_streaming_output, Some(true));
    let audio = d.audio.unwrap();
    assert_eq!(
        (audio.sample_rate, audio.num_channels, audio.sample_width),
        (22050, 1, 2)
    );
    assert_eq!(
        d.synthesis_options.unwrap().speaker.as_deref(),
        Some("Default")
    );
    let info = svc
        .get_voice_info(Request::new(grpc::VoiceRef {
            voice_key: "k".into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info.voice_key, "k");
}

#[test]
fn rule244_configless_backend_has_no_scales_and_speaker_default() {
    let svc = service(Limits::default());
    let d = register_model(
        &svc,
        "k",
        Arc::new(ConfiglessModel {
            speakers: HashMap::new(),
        }),
    )
    .unwrap();
    let o = d.synthesis_options.unwrap();
    assert_eq!(
        (
            o.speaker.as_deref(),
            o.length_scale,
            o.noise_scale,
            o.noise_w
        ),
        (Some("Default"), None, None, None)
    );
    assert!(o.parameters.is_empty());
}

// ---- options

fn set_req(
    key: &str,
    options: Option<grpc::SynthesisSettings>,
) -> Request<grpc::VoiceSynthesisSettings> {
    Request::new(grpc::VoiceSynthesisSettings {
        voice_key: key.into(),
        synthesis_options: options,
    })
}

#[tokio::test]
async fn rule041_named_scales_win_over_the_parameter_map() {
    let svc = service(Limits::default());
    register_model(&svc, "k", Arc::new(configurable())).unwrap();
    let options = grpc::SynthesisSettings {
        length_scale: Some(1.5),
        parameters: HashMap::from([
            ("length_scale".to_string(), 9.0),
            ("custom".to_string(), 0.25),
        ]),
        ..Default::default()
    };
    let out = svc
        .set_synthesis_options(set_req("k", Some(options)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(out.length_scale, Some(1.5));
    assert_eq!(out.parameters.get("custom"), Some(&0.25));
    assert!(!out.parameters.contains_key("length_scale"));
}

#[tokio::test]
async fn rule041_unknown_speaker_is_ignored_and_known_speaker_is_applied() {
    let svc = service(Limits::default());
    register_model(&svc, "k", Arc::new(configurable())).unwrap();
    let unknown = grpc::SynthesisSettings {
        speaker: Some("Nobody".into()),
        ..Default::default()
    };
    let out = svc
        .set_synthesis_options(set_req("k", Some(unknown)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(out.speaker.as_deref(), Some("Narrator"));
    let known = grpc::SynthesisSettings {
        speaker: Some("Guest".into()),
        ..Default::default()
    };
    let out = svc
        .set_synthesis_options(set_req("k", Some(known)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(out.speaker.as_deref(), Some("Guest"));
    let got = svc
        .get_synthesis_options(Request::new(grpc::VoiceRef {
            voice_key: "k".into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(got.speaker.as_deref(), Some("Guest"));
}

#[tokio::test]
async fn a_non_finite_or_out_of_range_value_is_refused_and_nothing_changes() {
    let svc = service(Limits::default());
    register_model(&svc, "k", Arc::new(configurable())).unwrap();
    let range = |name: &str| format!("`{name}` must be greater than 0 and at most 10");
    let noise = |name: &str| format!("`{name}` must be between 0 and 10");
    let cases = [
        ("length_scale", 0.0, range("length_scale")),
        ("length_scale", 10.5, range("length_scale")),
        ("noise_scale", -0.1, noise("noise_scale")),
        ("noise_w", 1e6, noise("noise_w")),
        ("noise_scale_w", f32::INFINITY, noise("noise_scale_w")),
        (
            "custom",
            f32::NAN,
            "`custom` must be a finite number".to_string(),
        ),
    ];
    for (name, value, message) in cases {
        let options = grpc::SynthesisSettings {
            parameters: HashMap::from([(name.to_string(), value)]),
            ..Default::default()
        };
        let status = svc
            .set_synthesis_options(set_req("k", Some(options)))
            .await
            .unwrap_err();
        assert_eq!(status.code(), Code::InvalidArgument, "{name}={value}");
        assert!(status.message().ends_with(&message), "{}", status.message());
    }
    let named = grpc::SynthesisSettings {
        length_scale: Some(f32::INFINITY),
        ..Default::default()
    };
    let status = svc
        .set_synthesis_options(set_req("k", Some(named)))
        .await
        .unwrap_err();
    assert_eq!(status.code(), Code::InvalidArgument);
    let current = svc.voice("k").unwrap().get_fallback_synthesis_config();
    assert!(current.unwrap().unwrap().parameters.is_empty());
}

#[tokio::test]
async fn scales_on_their_limits_are_accepted() {
    let svc = service(Limits::default());
    register_model(&svc, "k", Arc::new(configurable())).unwrap();
    let options = grpc::SynthesisSettings {
        length_scale: Some(10.0),
        noise_scale: Some(0.0),
        noise_w: Some(10.0),
        ..Default::default()
    };
    let out = svc
        .set_synthesis_options(set_req("k", Some(options)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        (out.length_scale, out.noise_scale, out.noise_w),
        (Some(10.0), Some(0.0), Some(10.0))
    );
}

#[tokio::test]
async fn rule041_set_without_options_is_invalid_argument_and_unknown_voice_not_found() {
    let svc = service(Limits::default());
    let status = svc
        .set_synthesis_options(set_req("nope", None))
        .await
        .unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (Code::InvalidArgument, "No synthesis options provided")
    );
    let status = svc
        .set_synthesis_options(set_req("nope", Some(Default::default())))
        .await
        .unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (
            Code::NotFound,
            "A voice with the key `nope` has not been loaded"
        )
    );
}

// ---- synthesis from phonemes

fn phonemes_req(text: &str, phonemes: &str) -> Request<grpc::SynthesisRequest> {
    let mut request = synth_req("p", text);
    request.get_mut().phonemes = Some(phonemes.into());
    request
}

fn phoneme_service(limits: Limits) -> (DengjenGrpcService, PhonemeModel) {
    let model = PhonemeModel::default();
    let svc = service(limits);
    register_model(
        &svc,
        "p",
        Arc::new(PhonemeModel {
            spoken: Arc::clone(&model.spoken),
            phonemized: Arc::clone(&model.phonemized),
        }),
    )
    .unwrap();
    (svc, model)
}

#[tokio::test]
async fn voice_descriptor_lists_the_sound_set() {
    let svc = service(Limits::default());
    let loaded = register_model(&svc, "p", Arc::new(PhonemeModel::default())).unwrap();
    let request = Request::new(grpc::VoiceRef {
        voice_key: "p".into(),
    });
    let info = svc.get_voice_info(request).await.unwrap().into_inner();
    assert_eq!(loaded.sound_set, ["a", "b"]);
    assert_eq!(info.sound_set, ["a", "b"]);
}

#[test]
fn a_model_without_a_phoneme_map_has_an_empty_sound_set() {
    let model = Arc::new(FakeModel {
        speakers: speakers(),
    });
    let loaded = register_model(&service(Limits::default()), "k", model).unwrap();
    assert!(loaded.sound_set.is_empty(), "{:?}", loaded.sound_set);
}

#[tokio::test]
async fn phonemes_request_skips_the_phonemizer() {
    let (svc, model) = phoneme_service(Limits::default());
    let mut request = phonemes_req("", "ab ba");
    request.get_mut().synthesis_mode = grpc::SynthesisMode::ModeBatched as i32;
    request.get_mut().batch_size = Some(0);
    let chunks: Vec<_> = svc
        .synthesize_utterance(request)
        .await
        .unwrap()
        .into_inner()
        .collect()
        .await;
    assert_eq!(chunks.len(), 1);
    assert!(!chunks[0].as_ref().unwrap().audio_bytes.is_empty());
    let realtime: Vec<_> = svc
        .synthesize_utterance_realtime(phonemes_req("", "ba"))
        .await
        .unwrap()
        .into_inner()
        .collect()
        .await;
    assert!(!realtime.is_empty());
    assert!(realtime.iter().all(Result::is_ok), "{realtime:?}");
    assert_eq!(*model.spoken.lock().unwrap(), ["ab ba", "ba"]);
    assert_eq!(model.phonemized.load(Ordering::SeqCst), 0);
}

/// The status both synthesis RPCs refuse `request` with.
async fn refusals(svc: &DengjenGrpcService, text: &str, phonemes: Option<&str>) -> [String; 2] {
    let request = || {
        let mut request = synth_req("p", text);
        request.get_mut().phonemes = phonemes.map(str::to_owned);
        request
    };
    let one_shot = svc.synthesize_utterance(request()).await.err().unwrap();
    let realtime = svc
        .synthesize_utterance_realtime(request())
        .await
        .err()
        .unwrap();
    [one_shot, realtime].map(|status| {
        assert_eq!(status.code(), Code::InvalidArgument, "{status:?}");
        status.message().to_owned()
    })
}

#[tokio::test]
async fn text_and_phonemes_together_are_rejected() {
    let (svc, _) = phoneme_service(Limits::default());
    let messages = refusals(&svc, "hi", Some("ab")).await;
    assert_eq!(messages, ["Set either `text` or `phonemes`, not both"; 2]);
}

#[tokio::test]
async fn neither_text_nor_phonemes_is_rejected() {
    let (svc, _) = phoneme_service(Limits::default());
    for phonemes in [None, Some(""), Some("  ")] {
        let messages = refusals(&svc, "", phonemes).await;
        assert_eq!(messages, ["Set `text` or `phonemes`"; 2], "{phonemes:?}");
    }
}

#[tokio::test]
async fn unknown_phoneme_is_rejected_by_name() {
    let (svc, model) = phoneme_service(Limits::default());
    let messages = refusals(&svc, "", Some("ab ʘ")).await;
    assert_eq!(messages, ["The voice has no phoneme `ʘ` (U+0298)"; 2]);
    assert!(model.spoken.lock().unwrap().is_empty());
}

#[tokio::test]
async fn phonemes_over_the_text_limit_are_rejected() {
    let (svc, _) = phoneme_service(Limits {
        max_text_bytes: 4,
        ..Limits::default()
    });
    let messages = refusals(&svc, "", Some("ab ab")).await;
    assert_eq!(
        messages,
        ["Request text is 5 bytes; the limit is 4 bytes"; 2]
    );
}

// ---- validation order and limits

#[tokio::test]
async fn rule133_text_limit_prosody_and_mode_checks() {
    let svc = service(Limits {
        max_text_bytes: 4,
        ..Limits::default()
    });
    register_model(
        &svc,
        "k",
        Arc::new(FakeModel {
            speakers: speakers(),
        }),
    )
    .unwrap();
    let status = svc
        .synthesize_utterance(synth_req("k", "12345"))
        .await
        .err()
        .unwrap();
    assert_eq!(
        (status.code(), status.message()),
        (
            Code::InvalidArgument,
            "Request text is 5 bytes; the limit is 4 bytes"
        )
    );
    let status = svc
        .synthesize_utterance_realtime(synth_req("k", "12345"))
        .await
        .err()
        .unwrap();
    assert_eq!(status.code(), Code::InvalidArgument);
    let mut bad = synth_req("k", "hi");
    bad.get_mut().prosody = Some(grpc::ProsodyControls {
        pitch: Some(101),
        ..Default::default()
    });
    let status = svc.synthesize_utterance(bad).await.err().unwrap();
    assert_eq!(
        status.message(),
        "`pitch` must be in the range 0-100, got 101"
    );
    let mut mode = synth_req("k", "hi");
    mode.get_mut().synthesis_mode = 9;
    assert_eq!(
        svc.synthesize_utterance(mode)
            .await
            .err()
            .unwrap()
            .message(),
        "Unrecognized synthesis_mode value: 9"
    );
    let mut batch = synth_req("k", "hi");
    batch.get_mut().synthesis_mode = grpc::SynthesisMode::ModeBatched as i32;
    batch.get_mut().batch_size = Some(0);
    assert_eq!(
        svc.synthesize_utterance(batch)
            .await
            .err()
            .unwrap()
            .message(),
        "batch_size must be greater than zero"
    );
}

// ---- chunk error stops the stream

#[tokio::test]
async fn rule188_a_chunk_error_is_the_last_item_and_hides_the_cause() {
    let svc = service(Limits::default());
    register_model(
        &svc,
        "k",
        Arc::new(FailingModel {
            detail: "/secret/model.onnx exploded".into(),
        }),
    )
    .unwrap();
    let mut stream = svc
        .synthesize_utterance(synth_req("k", "Hello there."))
        .await
        .unwrap()
        .into_inner();
    let first = stream.next().await.expect("an item").unwrap_err();
    assert_eq!(first.code(), Code::Internal);
    assert!(!first.message().contains("/secret"), "{}", first.message());
    assert!(
        stream.next().await.is_none(),
        "the stream must end after the error"
    );
}

#[tokio::test]
async fn rule227_realtime_on_a_model_without_streaming_reports_unimplemented_in_the_stream() {
    let svc = service(Limits::default());
    register_model(
        &svc,
        "k",
        Arc::new(ConfiglessModel {
            speakers: HashMap::new(),
        }),
    )
    .unwrap();
    let mut stream = svc
        .synthesize_utterance_realtime(synth_req("k", "Hello."))
        .await
        .unwrap()
        .into_inner();
    let status = stream.next().await.unwrap().unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (
            Code::Unimplemented,
            "Streaming synthesis is not supported for this model"
        )
    );
}

// ---- permits

#[tokio::test]
async fn rule225_a_busy_server_rejects_synthesis_instead_of_queueing() {
    let svc = service(Limits {
        max_concurrent_synthesis: 1,
        ..Limits::default()
    });
    let release = Arc::new(AtomicBool::new(false));
    let gate = OpenOnDrop(Arc::clone(&release));
    register_model(
        &svc,
        "k",
        Arc::new(GatedModel {
            release: Arc::clone(&release),
        }),
    )
    .unwrap();
    let held = svc
        .synthesize_utterance(synth_req("k", "Hello."))
        .await
        .unwrap();
    let status = svc
        .synthesize_utterance(synth_req("k", "Hello."))
        .await
        .err()
        .unwrap();
    assert_eq!(
        (status.code(), status.message()),
        (
            Code::ResourceExhausted,
            "Too many concurrent synthesis tasks; the limit is 1"
        )
    );
    drop(gate);
    let mut stream = held.into_inner();
    while stream.next().await.is_some() {}
}

#[tokio::test]
async fn a_client_that_leaves_stops_synthesis_and_frees_the_slot() {
    let svc = service(Limits {
        max_concurrent_synthesis: 1,
        ..Limits::default()
    });
    let release = Arc::new(AtomicBool::new(false));
    let spoken = Arc::new(AtomicUsize::new(0));
    let model = ManySentences {
        release: Arc::clone(&release),
        spoken: Arc::clone(&spoken),
    };
    register_model(&svc, "k", Arc::new(model)).unwrap();
    drop(svc.synthesize_utterance(synth_req("k", "Hello.")).await);
    release.store(true, Ordering::SeqCst);

    for _ in 0..1000 {
        if svc
            .synthesize_utterance(synth_req("k", "Hi."))
            .await
            .is_ok()
        {
            assert!(spoken.load(Ordering::SeqCst) < ManySentences::COUNT);
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("the abandoned synthesis still holds its slot");
}

struct Echo;
impl Transcriber for Echo {
    fn transcribe(&self, samples: &[f32], rate: i32) -> Result<String, RecognitionError> {
        Ok(format!("{}:{rate}", samples.len()))
    }
}
struct Failing(RecognitionError);
impl Transcriber for Failing {
    fn transcribe(&self, _: &[f32], _: i32) -> Result<String, RecognitionError> {
        Err(self.0.clone())
    }
}

fn recog(pcm: Vec<u8>, rate: u32) -> Request<grpc::RecognizeRequest> {
    Request::new(grpc::RecognizeRequest {
        pcm_s16le: pcm,
        sample_rate: rate,
    })
}

#[tokio::test]
async fn rule134_recognition_paths() {
    let svc = service(Limits::default()).with_transcriber(Some(Arc::new(Echo)));
    let reply = svc
        .recognize(recog(vec![0; 8], 16000))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(reply.text, "4:16000");
    let status = svc.recognize(recog(vec![0; 3], 16000)).await.unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (Code::InvalidArgument, "PCM byte count must be even")
    );
    let status = svc
        .recognize(recog(vec![0; 2], u32::MAX))
        .await
        .unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (Code::InvalidArgument, "Sample rate is out of range")
    );
    let failing = service(Limits::default())
        .with_transcriber(Some(Arc::new(Failing(RecognitionError::Failed))));
    let status = failing
        .recognize(recog(vec![0; 2], 16000))
        .await
        .unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (Code::Internal, "Recognition failed")
    );
    let none = service(Limits::default());
    let status = none.recognize(recog(vec![0; 2], 16000)).await.unwrap_err();
    #[cfg(not(feature = "stt"))]
    let expected = (
        Code::Unimplemented,
        "This build does not include speech recognition",
    );
    #[cfg(feature = "stt")]
    let expected = (
        Code::FailedPrecondition,
        "No speech recognition model is configured",
    );
    assert_eq!((status.code(), status.message()), expected);
}

#[tokio::test]
async fn rule225_recognition_permit_message() {
    struct Slow(Arc<AtomicBool>);
    impl Transcriber for Slow {
        fn transcribe(&self, _: &[f32], _: i32) -> Result<String, RecognitionError> {
            while !self.0.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Ok(String::new())
        }
    }
    let release = Arc::new(AtomicBool::new(false));
    let gate = OpenOnDrop(Arc::clone(&release));
    let svc = Arc::new(
        service(Limits::default()).with_transcriber(Some(Arc::new(Slow(Arc::clone(&release))))),
    );
    let busy = Arc::clone(&svc);
    let first = tokio::spawn(async move { busy.recognize(recog(vec![0; 2], 16000)).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let status = svc.recognize(recog(vec![0; 2], 16000)).await.unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (
            Code::ResourceExhausted,
            "Too many concurrent recognitions; the limit is 1"
        )
    );
    drop(gate);
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_failed_recognition_frees_its_slot() {
    let svc = service(Limits {
        max_concurrent_recognition: 1,
        ..Limits::default()
    })
    .with_transcriber(Some(Arc::new(Failing(RecognitionError::Failed))));
    for attempt in 1..=2 {
        let status = svc.recognize(recog(vec![0; 2], 16000)).await.unwrap_err();
        assert_eq!(
            (status.code(), status.message()),
            (Code::Internal, "Recognition failed"),
            "attempt {attempt}"
        );
    }
}

#[tokio::test]
async fn recognition_does_not_use_synthesis_slots() {
    let svc = service(Limits {
        max_concurrent_synthesis: 1,
        ..Limits::default()
    })
    .with_transcriber(Some(Arc::new(Echo)));
    let release = Arc::new(AtomicBool::new(false));
    let gate = OpenOnDrop(Arc::clone(&release));
    let model = GatedModel {
        release: Arc::clone(&release),
    };
    register_model(&svc, "k", Arc::new(model)).unwrap();
    let _held = svc
        .synthesize_utterance(synth_req("k", "Hello."))
        .await
        .unwrap();
    let busy = svc.synthesize_utterance(synth_req("k", "Hello.")).await;
    let reply = svc.recognize(recog(vec![0; 8], 16000)).await;
    drop(gate);

    assert_eq!(busy.err().unwrap().code(), Code::ResourceExhausted);
    assert_eq!(reply.unwrap().into_inner().text, "4:16000");
}

// ---- catalogue without a store, install permit message

#[tokio::test]
async fn rule135_without_a_store_every_catalogue_rpc_is_failed_precondition() {
    let svc = service(Limits::default());
    let expect = |s: tonic::Status| {
        assert_eq!(
            (s.code(), s.message().to_owned()),
            (
                Code::FailedPrecondition,
                "No voice catalogue is configured".to_owned()
            )
        )
    };
    expect(
        svc.fetch_catalogue(Request::new(grpc::Empty {}))
            .await
            .unwrap_err(),
    );
    expect(
        svc.list_voices(Request::new(grpc::ListVoicesRequest::default()))
            .await
            .unwrap_err(),
    );
    expect(
        svc.list_installed_voices(Request::new(grpc::Empty {}))
            .await
            .unwrap_err(),
    );
    expect(
        svc.remove_voice(Request::new(grpc::RemoveVoiceRequest::default()))
            .await
            .unwrap_err(),
    );
    expect(
        svc.install_voice(Request::new(grpc::InstallVoiceRequest::default()))
            .await
            .err()
            .unwrap(),
    );
}

#[tokio::test]
async fn rule186_load_voice_refusal_is_not_found_with_the_fixed_message() {
    let svc = service(Limits::default());
    let request = Request::new(grpc::VoiceConfigLocation {
        path: "/no/such/voice.json".into(),
    });
    let status = svc.load_voice(request).await.unwrap_err();
    assert_eq!(
        (status.code(), status.message()),
        (Code::NotFound, "The voice could not be loaded")
    );
}

/// Holds every install until it is released or cancelled.
struct Parked(Arc<AtomicBool>);
impl VoiceStore for Parked {
    fn fetch_catalogue(&self) -> VoiceResult<usize> {
        Ok(0)
    }
    fn list(&self, _: Option<&str>) -> VoiceResult<Vec<Voice>> {
        Ok(Vec::new())
    }
    fn inventory(&self) -> VoiceResult<Inventory> {
        Ok(Inventory {
            installed: Vec::new(),
            damaged: Vec::new(),
        })
    }
    fn remove(&self, _: &str) -> VoiceResult<()> {
        Ok(())
    }
    fn install(
        &self,
        _: &str,
        on_progress: &mut dyn FnMut(Progress),
        cancelled: &dyn Fn() -> bool,
    ) -> VoiceResult<()> {
        on_progress(Progress { done: 1, total: 2 });
        while !self.0.load(Ordering::SeqCst) && !cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(())
    }
}

#[tokio::test]
async fn a_client_that_leaves_cancels_its_install_and_frees_the_slot() {
    let never = Arc::new(AtomicBool::new(false));
    let svc = service(Limits::default()).with_voice_store(Some(Arc::new(Parked(never))));
    let install = || svc.install_voice(Request::new(grpc::InstallVoiceRequest { key: "k".into() }));
    drop(install().await.unwrap());

    for _ in 0..1000 {
        if install().await.is_ok() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("the abandoned install still holds its slot");
}

#[tokio::test]
async fn rule245_installs_beyond_the_limit_report_the_permit_message() {
    let release = Arc::new(AtomicBool::new(false));
    let svc =
        service(Limits::default()).with_voice_store(Some(Arc::new(Parked(Arc::clone(&release)))));
    let first = svc
        .install_voice(Request::new(grpc::InstallVoiceRequest { key: "k".into() }))
        .await
        .unwrap();
    let status = svc
        .install_voice(Request::new(grpc::InstallVoiceRequest { key: "k".into() }))
        .await
        .err()
        .unwrap();
    assert_eq!(
        (status.code(), status.message()),
        (
            Code::ResourceExhausted,
            "Too many concurrent voice installs; the limit is 1"
        )
    );
    release.store(true, Ordering::SeqCst);
    let mut stream = first.into_inner();
    let progress = stream.next().await.unwrap().unwrap();
    assert_eq!((progress.done_bytes, progress.total_bytes), (1, 2));
}

#[test]
fn rule041_default_and_fallback_configs_are_distinct_reads() {
    let model = configurable();
    assert_eq!(
        model
            .get_default_synthesis_config()
            .unwrap()
            .unwrap()
            .speaker,
        Some(0)
    );
}
