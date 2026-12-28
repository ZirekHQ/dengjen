//! Black-box contract suite: launches the built server and asserts exact statuses, messages and
//! output.
mod common;

use common::*;
use dengjen_tts_grpc::grpc;
use std::collections::HashMap;
use tonic::Code;

const AUTH_MISSING: &str = "Missing or invalid credentials";
const NO_STORE: &str = "No voice catalogue is configured";

// ---------------------------------------------------------------- startup, port, auth

#[tokio::test]
async fn rule189_rule211_announcement_line_then_version_over_loopback() {
    let server = Server::start(&[]);
    assert_ne!(server.port, 0);
    let mut client = server.connect().await;
    let version = client
        .rpc
        .get_dengjen_version(client.req(grpc::Empty {}))
        .await
        .unwrap();
    assert_eq!(version.into_inner().version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn rule210_missing_credentials_are_unauthenticated() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let status = status_of(
        client
            .rpc
            .get_dengjen_version(req_with_authorization(grpc::Empty {}, None))
            .await,
    );
    assert_status(&status, Code::Unauthenticated, AUTH_MISSING);
}

#[tokio::test]
async fn rule210_wrong_and_malformed_credentials_get_the_same_status() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    for value in [
        "Bearer fake-test-token-0001",
        "Bearer ",
        "Basic fake-test-token-0000-padding-0000",
        "fake-test-token-0000-padding-0000",
        "Bearer fake-test-token-0000-padding-00000",
    ] {
        let request = req_with_authorization(grpc::Empty {}, Some(value));
        let status = status_of(client.rpc.get_dengjen_version(request).await);
        assert_status(&status, Code::Unauthenticated, AUTH_MISSING);
    }
}

#[tokio::test]
async fn rule210_bearer_scheme_is_case_insensitive_and_token_is_trimmed() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    for value in [
        "bEaReR fake-test-token-0000-padding-0000",
        "BEARER fake-test-token-0000-padding-0000",
        "Bearer  fake-test-token-0000-padding-0000",
    ] {
        let request = req_with_authorization(grpc::Empty {}, Some(value));
        let reply = client.rpc.get_dengjen_version(request).await.unwrap();
        assert_eq!(
            reply.into_inner().version,
            env!("CARGO_PKG_VERSION"),
            "{value}"
        );
    }
}

#[tokio::test]
async fn rule210_every_rpc_is_guarded_by_the_token() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let results = [
        status_of(
            client
                .rpc
                .load_voice(req_with_authorization(
                    grpc::VoiceConfigLocation { path: "x".into() },
                    None,
                ))
                .await,
        ),
        status_of(
            client
                .rpc
                .get_voice_info(req_with_authorization(
                    grpc::VoiceRef {
                        voice_key: "x".into(),
                    },
                    None,
                ))
                .await,
        ),
        status_of(
            client
                .rpc
                .get_synthesis_options(req_with_authorization(
                    grpc::VoiceRef {
                        voice_key: "x".into(),
                    },
                    None,
                ))
                .await,
        ),
        status_of(
            client
                .rpc
                .recognize(req_with_authorization(
                    grpc::RecognizeRequest::default(),
                    None,
                ))
                .await,
        ),
        status_of(
            client
                .rpc
                .fetch_catalogue(req_with_authorization(grpc::Empty {}, None))
                .await,
        ),
        status_of(
            client
                .rpc
                .list_installed_voices(req_with_authorization(grpc::Empty {}, None))
                .await,
        ),
        status_of(
            client
                .rpc
                .remove_voice(req_with_authorization(
                    grpc::RemoveVoiceRequest::default(),
                    None,
                ))
                .await,
        ),
        status_of(
            client
                .rpc
                .list_voices(req_with_authorization(
                    grpc::ListVoicesRequest::default(),
                    None,
                ))
                .await,
        ),
        status_of(
            client
                .rpc
                .set_synthesis_options(req_with_authorization(
                    grpc::VoiceSynthesisSettings::default(),
                    None,
                ))
                .await,
        ),
        stream_status(
            client
                .rpc
                .synthesize_utterance(req_with_authorization(
                    grpc::SynthesisRequest::default(),
                    None,
                ))
                .await,
        )
        .await,
        stream_status(
            client
                .rpc
                .synthesize_utterance_realtime(req_with_authorization(
                    grpc::SynthesisRequest::default(),
                    None,
                ))
                .await,
        )
        .await,
        stream_status(
            client
                .rpc
                .install_voice(req_with_authorization(
                    grpc::InstallVoiceRequest::default(),
                    None,
                ))
                .await,
        )
        .await,
    ];
    for status in results {
        assert_status(&status, Code::Unauthenticated, AUTH_MISSING);
    }
}

#[tokio::test]
async fn rule210_opt_out_lets_unauthenticated_calls_through() {
    let server = Server::start_without_token(&[("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED", "1")]);
    let mut client = server.connect().await;
    let reply = client
        .rpc
        .get_dengjen_version(client.req(grpc::Empty {}))
        .await
        .unwrap();
    assert_eq!(reply.into_inner().version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn rule210_a_set_token_wins_over_the_opt_out() {
    let server = Server::start(&[("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED", "1")]);
    let mut client = server.connect().await;
    let status = status_of(
        client
            .rpc
            .get_dengjen_version(req_with_authorization(grpc::Empty {}, None))
            .await,
    );
    assert_status(&status, Code::Unauthenticated, AUTH_MISSING);
}

#[test]
fn rule210_no_token_and_no_opt_out_refuses_to_start() {
    let (code, stderr) = expect_startup_failure(&[], false);
    assert_eq!(code, Some(1));
    assert!(
        stderr.contains("DENGJEN_GRPC_AUTH_TOKEN is not set: set it to a random token"),
        "{stderr}"
    );
    assert!(
        stderr.contains("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED=1"),
        "{stderr}"
    );
}

#[test]
fn rule210_an_opt_out_other_than_1_refuses_to_start() {
    let (_, stderr) =
        expect_startup_failure(&[("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED", "yes")], false);
    assert!(
        stderr.contains("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED must be 1 or unset"),
        "{stderr}"
    );
}

#[test]
fn rule210_a_token_with_whitespace_inside_refuses_to_start() {
    let (_, stderr) =
        expect_startup_failure(&[("DENGJEN_GRPC_AUTH_TOKEN", "fake token 0000")], false);
    assert!(
        stderr.contains("DENGJEN_GRPC_AUTH_TOKEN must contain only visible ASCII characters"),
        "{stderr}"
    );
}

#[test]
fn rule189_a_bad_port_refuses_to_start() {
    let (_, stderr) = expect_startup_failure(&[("DENGJEN_GRPC_SERVER_PORT", "notaport")], true);
    assert!(
        stderr.contains(
            "DENGJEN_GRPC_SERVER_PORT must be a port number from 0 to 65535, got `notaport`"
        ),
        "{stderr}"
    );
}

// ---------------------------------------------------------------- limits

#[tokio::test]
async fn rule131_rule133_text_over_the_limit_is_refused_before_the_voice_lookup() {
    let server = Server::start(&[("DENGJEN_GRPC_MAX_TEXT_BYTES", "10")]);
    let mut client = server.connect().await;
    let request = |text: &str| grpc::SynthesisRequest {
        voice_key: UNLOADED_KEY.into(),
        text: text.into(),
        ..Default::default()
    };
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance(client.req(request("12345678901")))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "Request text is 11 bytes; the limit is 10 bytes",
    );
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance_realtime(client.req(request("12345678901")))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "Request text is 11 bytes; the limit is 10 bytes",
    );
    // Multi-byte text counts bytes, not characters.
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance(client.req(request("êêêêêê")))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "Request text is 12 bytes; the limit is 10 bytes",
    );
    // Exactly at the limit passes the size check and reaches the voice lookup.
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance(client.req(request("1234567890")))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::NotFound,
        &format!("A voice with the key `{UNLOADED_KEY}` has not been loaded"),
    );
}

#[tokio::test]
async fn rule224_default_text_limit_is_65536_bytes() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let request = grpc::SynthesisRequest {
        voice_key: UNLOADED_KEY.into(),
        text: "a".repeat(65537),
        ..Default::default()
    };
    let status = stream_status(client.rpc.synthesize_utterance(client.req(request)).await).await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "Request text is 65537 bytes; the limit is 65536 bytes",
    );
}

#[test]
fn rule224_an_unusable_limit_value_refuses_to_start() {
    let (_, stderr) = expect_startup_failure(&[("DENGJEN_GRPC_MAX_TEXT_BYTES", "abc")], true);
    assert!(
        stderr.contains("DENGJEN_GRPC_MAX_TEXT_BYTES must be a positive whole number, got `abc`"),
        "{stderr}"
    );
}

#[tokio::test]
async fn rule224_message_size_cap_rejects_a_larger_request() {
    let server = Server::start(&[("DENGJEN_GRPC_MAX_MESSAGE_BYTES", "1024")]);
    let mut client = server.connect().await;
    let request = grpc::RecognizeRequest {
        pcm_s16le: vec![0; 4096],
        sample_rate: 16000,
    };
    let status = status_of(client.rpc.recognize(client.req(request)).await);
    assert_eq!(status.code(), Code::OutOfRange, "{status:?}");
    assert!(
        status.message().contains("limit is: 1024 bytes"),
        "{status:?}"
    );
}

// ---------------------------------------------------------------- validation order

#[tokio::test]
async fn rule041_set_options_without_a_payload_is_invalid_even_for_an_unknown_voice() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let request = grpc::VoiceSynthesisSettings {
        voice_key: "nope".into(),
        synthesis_options: None,
    };
    let status = status_of(client.rpc.set_synthesis_options(client.req(request)).await);
    assert_status(
        &status,
        Code::InvalidArgument,
        "No synthesis options provided",
    );
}

#[tokio::test]
async fn rule186_unknown_voice_key_is_not_found_on_every_voice_rpc() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let expected = "A voice with the key `nope` has not been loaded";
    let status = status_of(
        client
            .rpc
            .get_voice_info(client.req(grpc::VoiceRef {
                voice_key: "nope".into(),
            }))
            .await,
    );
    assert_status(&status, Code::NotFound, expected);
    let status = status_of(
        client
            .rpc
            .get_synthesis_options(client.req(grpc::VoiceRef {
                voice_key: "nope".into(),
            }))
            .await,
    );
    assert_status(&status, Code::NotFound, expected);
    let set = grpc::VoiceSynthesisSettings {
        voice_key: "nope".into(),
        synthesis_options: Some(grpc::SynthesisSettings::default()),
    };
    let status = status_of(client.rpc.set_synthesis_options(client.req(set)).await);
    assert_status(&status, Code::NotFound, expected);
    let synth = grpc::SynthesisRequest {
        voice_key: "nope".into(),
        text: "hi".into(),
        ..Default::default()
    };
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance(client.req(synth.clone()))
            .await,
    )
    .await;
    assert_status(&status, Code::NotFound, expected);
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance_realtime(client.req(synth))
            .await,
    )
    .await;
    assert_status(&status, Code::NotFound, expected);
}

#[tokio::test]
async fn rule132_prosody_values_above_100_are_invalid_before_the_voice_lookup() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let cases = [
        (
            grpc::ProsodyControls {
                rate: Some(101),
                ..Default::default()
            },
            "`rate` must be in the range 0-100, got 101",
        ),
        (
            grpc::ProsodyControls {
                volume: Some(4_294_967_295),
                ..Default::default()
            },
            "`volume` must be in the range 0-100, got 4294967295",
        ),
        (
            grpc::ProsodyControls {
                pitch: Some(300),
                ..Default::default()
            },
            "`pitch` must be in the range 0-100, got 300",
        ),
    ];
    for (prosody, message) in cases {
        let request = grpc::SynthesisRequest {
            voice_key: "nope".into(),
            text: "hi".into(),
            prosody: Some(prosody),
            ..Default::default()
        };
        let status = stream_status(
            client
                .rpc
                .synthesize_utterance(client.req(request.clone()))
                .await,
        )
        .await;
        assert_status(&status, Code::InvalidArgument, message);
        let status = stream_status(
            client
                .rpc
                .synthesize_utterance_realtime(client.req(request))
                .await,
        )
        .await;
        assert_status(&status, Code::InvalidArgument, message);
    }
    // 0 and 100 are inside the range, so the request reaches the voice lookup.
    let edge = grpc::ProsodyControls {
        rate: Some(0),
        volume: Some(100),
        pitch: Some(100),
        appended_silence_ms: Some(4_000_000_000),
    };
    let request = grpc::SynthesisRequest {
        voice_key: "nope".into(),
        text: "hi".into(),
        prosody: Some(edge),
        ..Default::default()
    };
    let status = stream_status(client.rpc.synthesize_utterance(client.req(request)).await).await;
    assert_eq!(status.code(), Code::NotFound);
}

#[tokio::test]
async fn rule042_rule133_mode_and_batch_size_are_validated_before_text_and_voice() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let base = grpc::SynthesisRequest {
        voice_key: "nope".into(),
        text: "hi".into(),
        ..Default::default()
    };
    let bad_mode = grpc::SynthesisRequest {
        synthesis_mode: 7,
        ..base.clone()
    };
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance(client.req(bad_mode.clone()))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "Unrecognized synthesis_mode value: 7",
    );
    // The realtime RPC ignores the mode field entirely.
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance_realtime(client.req(bad_mode))
            .await,
    )
    .await;
    assert_eq!(status.code(), Code::NotFound);

    let zero_batch = grpc::SynthesisRequest {
        synthesis_mode: grpc::SynthesisMode::ModeBatched as i32,
        batch_size: Some(0),
        ..base.clone()
    };
    let status = stream_status(
        client
            .rpc
            .synthesize_utterance(client.req(zero_batch))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "batch_size must be greater than zero",
    );

    // Other modes do not validate batch_size, and batched without it reaches the voice lookup.
    for (mode, batch) in [
        (grpc::SynthesisMode::ModeLazy, Some(0)),
        (grpc::SynthesisMode::ModeParallel, Some(0)),
        (grpc::SynthesisMode::ModeUnspecified, Some(0)),
        (grpc::SynthesisMode::ModeBatched, None),
        (grpc::SynthesisMode::ModeBatched, Some(4)),
    ] {
        let request = grpc::SynthesisRequest {
            synthesis_mode: mode as i32,
            batch_size: batch,
            ..base.clone()
        };
        let status =
            stream_status(client.rpc.synthesize_utterance(client.req(request)).await).await;
        assert_eq!(status.code(), Code::NotFound, "{mode:?} {batch:?}");
    }
}

// ---------------------------------------------------------------- recognition

#[cfg(not(feature = "stt"))]
#[tokio::test]
async fn rule134_recognize_without_a_model_in_a_build_without_stt() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let request = grpc::RecognizeRequest {
        pcm_s16le: vec![0, 0],
        sample_rate: 16000,
    };
    let status = status_of(client.rpc.recognize(client.req(request)).await);
    assert_status(
        &status,
        Code::Unimplemented,
        "This build does not include speech recognition",
    );
}

#[test]
fn rule092_partial_recognition_variables_refuse_to_start() {
    let (_, stderr) =
        expect_startup_failure(&[("DENGJEN_GRPC_STT_MODEL_DIR", "/fake/model")], true);
    assert!(
        stderr.contains("DENGJEN_GRPC_STT_MODEL_DIR, DENGJEN_GRPC_STT_MODEL_SHA256 and DENGJEN_GRPC_STT_TOKENS_SHA256 must be set together"),
        "{stderr}"
    );
}

// ---------------------------------------------------------------- catalogue without a store

#[tokio::test]
async fn rule135_catalogue_rpcs_without_a_store_are_failed_precondition() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let status = status_of(client.rpc.fetch_catalogue(client.req(grpc::Empty {})).await);
    assert_status(&status, Code::FailedPrecondition, NO_STORE);
    let status = status_of(
        client
            .rpc
            .list_voices(client.req(grpc::ListVoicesRequest::default()))
            .await,
    );
    assert_status(&status, Code::FailedPrecondition, NO_STORE);
    let status = status_of(
        client
            .rpc
            .list_installed_voices(client.req(grpc::Empty {}))
            .await,
    );
    assert_status(&status, Code::FailedPrecondition, NO_STORE);
    let status = status_of(
        client
            .rpc
            .remove_voice(client.req(grpc::RemoveVoiceRequest {
                key: VOICE_KEY.into(),
            }))
            .await,
    );
    assert_status(&status, Code::FailedPrecondition, NO_STORE);
    let status = stream_status(
        client
            .rpc
            .install_voice(client.req(grpc::InstallVoiceRequest {
                key: VOICE_KEY.into(),
            }))
            .await,
    )
    .await;
    assert_status(&status, Code::FailedPrecondition, NO_STORE);
}

#[test]
fn rule135_a_partial_voice_manager_configuration_refuses_to_start() {
    let (_, stderr) = expect_startup_failure(&[("DENGJEN_GRPC_VOICES_DIR", "/fake/voices")], true);
    assert!(
        stderr.contains("DENGJEN_GRPC_VOICES_CATALOGUE_URL, DENGJEN_GRPC_VOICES_FILES_BASE_URL must be set together with the other voice variables"),
        "{stderr}"
    );
}

// ---------------------------------------------------------------- voice roots and load refusals

#[test]
fn rule093_a_root_that_is_not_a_directory_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("no-such-dir");
    let (_, stderr) = expect_startup_failure(
        &[("DENGJEN_GRPC_VOICE_ROOTS", &missing.display().to_string())],
        true,
    );
    assert!(
        stderr.contains("DENGJEN_GRPC_VOICE_ROOTS entry `"),
        "{stderr}"
    );
    assert!(stderr.contains("is not an existing directory"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn rule093_a_roots_list_with_no_directory_refuses_to_start() {
    let (_, stderr) = expect_startup_failure(&[("DENGJEN_GRPC_VOICE_ROOTS", ":")], true);
    assert!(
        stderr.contains("DENGJEN_GRPC_VOICE_ROOTS lists no directory"),
        "{stderr}"
    );
}

const COULD_NOT_LOAD: &str = "The voice could not be loaded";

fn start_allowing(dirs: &[&std::path::Path], vars: &[(&str, &str)]) -> Server {
    let roots = std::env::join_paths(dirs).unwrap().into_string().unwrap();
    let mut all = vec![("DENGJEN_GRPC_VOICE_ROOTS", roots.as_str())];
    all.extend_from_slice(vars);
    Server::start(&all)
}

fn folder_of(config: &std::path::Path) -> std::path::PathBuf {
    let canonical = config.canonicalize().unwrap();
    canonical.parent().unwrap().to_path_buf()
}

#[tokio::test]
async fn rule093_rule226_every_load_refusal_answers_identically() {
    let dir = tempfile::tempdir().unwrap();
    let allowed = dir.path().join("allowed");
    let other = dir.path().join("other");
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let inside_invalid = allowed.join("voice.json");
    std::fs::write(&inside_invalid, "{}").unwrap();
    let outside = other.join("voice.json");
    std::fs::write(&outside, "{}").unwrap();
    let oversize = allowed.join("big.json");
    std::fs::write(&oversize, vec![b' '; 1024 * 1024 + 1]).unwrap();
    let roots = allowed.display().to_string();
    let server = Server::start(&[("DENGJEN_GRPC_VOICE_ROOTS", &roots)]);
    let mut client = server.connect().await;
    let candidates = [
        outside,                      // outside the roots
        allowed.join("missing.json"), // cannot be resolved
        allowed.clone(),              // not a regular file
        oversize,                     // over the 1 MiB config limit
        inside_invalid,               // allowed but not a valid voice config
    ];
    for path in candidates {
        let request = grpc::VoiceConfigLocation {
            path: path.display().to_string(),
        };
        let status = status_of(client.rpc.load_voice(client.req(request)).await);
        assert_status(&status, Code::NotFound, COULD_NOT_LOAD);
    }
}

#[tokio::test]
async fn config_text_is_escaped_in_every_log_line() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("voice.json");
    std::fs::write(
        &config,
        r#"{"model_type": "kokoro", "model_path": "../a\u001b[2J\nforged\u202e\udb40\udc41c",
            "voices_dir": "v", "vocab_path": "v.json", "sample_rate": 24000, "voices": ["af"]}"#,
    )
    .unwrap();
    let server = start_allowing(&[dir.path()], &[]);
    let mut client = server.connect().await;
    let request = client.req(grpc::VoiceConfigLocation {
        path: config.display().to_string(),
    });

    let status = status_of(client.rpc.load_voice(request).await);

    assert_status(&status, Code::NotFound, COULD_NOT_LOAD);
    let log = std::fs::read_to_string(server.dir.path().join("stderr.log")).unwrap();
    let escaped = r"`../a\u{1b}[2J\nforged\u{202e}\u{e0041}c`";
    let lines = log.lines().filter(|line| line.contains(escaped)).count();
    assert_eq!(lines, 2, "{log:?}");
    let raw = |c: char| (c.is_control() && c != '\n') || "\u{202e}\u{e0041}".contains(c);
    assert!(!log.contains(raw), "{log:?}");
}

#[cfg(unix)]
#[test]
fn a_roots_value_that_is_not_unicode_refuses_to_start_even_when_its_lossy_form_exists() {
    use std::os::unix::ffi::OsStringExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("caf\u{FFFD}")).unwrap();
    let mut raw = dir.path().as_os_str().as_encoded_bytes().to_vec();
    raw.extend_from_slice(b"/caf\xe9");
    let roots = std::ffi::OsString::from_vec(raw);

    let Started::Exited { stderr, .. } = launch_os(&[("DENGJEN_GRPC_VOICE_ROOTS", &roots)], true)
    else {
        panic!("the server started with roots that are not valid Unicode");
    };

    assert!(
        stderr.contains("DENGJEN_GRPC_VOICE_ROOTS is not valid Unicode"),
        "{stderr}"
    );
}

#[tokio::test]
async fn rule226_an_open_server_gives_the_same_answer_for_a_missing_config() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;
    let request = grpc::VoiceConfigLocation {
        path: "/no/such/dengjen-test-voice.json".into(),
    };
    let status = status_of(client.rpc.load_voice(client.req(request)).await);
    assert_status(&status, Code::NotFound, COULD_NOT_LOAD);
}

/// Writes a Kokoro voice into `dir` whose `model.onnx` links to `network`, and returns its config.
#[cfg(unix)]
fn kokoro_voice_linking_to(dir: &std::path::Path, network: &std::path::Path) -> String {
    let config = r#"{"model_type": "kokoro", "model_path": "model.onnx", "voices_dir": "voices",
        "vocab_path": "tokenizer.json", "sample_rate": 24000, "voices": ["af_x"]}"#;
    let vocabulary = r#"{"model": {"vocab": {"$": 0, " ": 1, "a": 2}}}"#;
    std::fs::create_dir(dir.join("voices")).unwrap();
    std::fs::write(dir.join("voices/af_x.bin"), vec![0; 510 * 256 * 4]).unwrap();
    std::fs::write(dir.join("tokenizer.json"), vocabulary).unwrap();
    std::fs::write(dir.join("config.json"), config).unwrap();
    std::os::unix::fs::symlink(network, dir.join("model.onnx")).unwrap();
    dir.join("config.json").display().to_string()
}

#[cfg(unix)]
#[tokio::test]
async fn a_kokoro_network_that_links_out_of_its_folder_is_refused_without_the_cause() {
    let echo = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dengjen/models/kokoro/tests/fixtures/echo.onnx"
    );
    let (inside, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::copy(echo, inside.path().join("network.onnx")).unwrap();
    let kept = kokoro_voice_linking_to(inside.path(), &inside.path().join("network.onnx"));
    let escaping = kokoro_voice_linking_to(outside.path(), std::path::Path::new(echo));
    let server = start_allowing(&[inside.path(), outside.path()], &[]);
    let mut client = server.connect().await;

    let request = client.req(grpc::VoiceConfigLocation { path: kept });
    client.rpc.load_voice(request).await.unwrap();
    let request = client.req(grpc::VoiceConfigLocation { path: escaping });
    let status = status_of(client.rpc.load_voice(request).await);

    assert_status(&status, Code::NotFound, COULD_NOT_LOAD);
    let log = std::fs::read_to_string(server.dir.path().join("stderr.log")).unwrap();
    assert!(
        log.contains("`model_path` must be a relative path inside the voice directory"),
        "{log}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn without_voice_roots_only_the_voices_directory_loads() {
    let echo = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dengjen/models/kokoro/tests/fixtures/echo.onnx"
    );
    let (managed, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let voice = |dir: &std::path::Path| {
        std::fs::copy(echo, dir.join("network.onnx")).unwrap();
        kokoro_voice_linking_to(dir, &dir.join("network.onnx"))
    };
    let (inside, outside) = (voice(managed.path()), voice(other.path()));
    let voices_dir = managed.path().display().to_string();
    let server = Server::start(&[("DENGJEN_VOICES_DIR", &voices_dir)]);
    let mut client = server.connect().await;

    let request = client.req(grpc::VoiceConfigLocation { path: inside });
    client.rpc.load_voice(request).await.unwrap();
    let request = client.req(grpc::VoiceConfigLocation { path: outside });
    let status = status_of(client.rpc.load_voice(request).await);

    assert_status(&status, Code::NotFound, COULD_NOT_LOAD);
}

#[cfg(all(unix, feature = "cuda"))]
#[tokio::test]
async fn a_cuda_build_offers_its_voices_to_the_cuda_provider() {
    let echo = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dengjen/models/kokoro/tests/fixtures/echo.onnx"
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(echo, dir.path().join("network.onnx")).unwrap();
    let path = kokoro_voice_linking_to(dir.path(), &dir.path().join("network.onnx"));
    let server = start_allowing(&[dir.path()], &[]);
    let mut client = server.connect().await;

    let request = client.req(grpc::VoiceConfigLocation { path });
    client.rpc.load_voice(request).await.unwrap();

    let log = std::fs::read_to_string(server.dir.path().join("stderr.log")).unwrap();
    assert!(log.contains("CUDAExecutionProvider"), "{log}");
}

#[tokio::test]
async fn a_line_break_in_a_requested_path_cannot_forge_a_log_line() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;

    let request = client.req(grpc::VoiceConfigLocation {
        path: "/v/a\n[ERROR] forged line\r\n/b.json".into(),
    });
    let status = status_of(client.rpc.load_voice(request).await);

    assert_status(&status, Code::NotFound, COULD_NOT_LOAD);
    let log = std::fs::read_to_string(server.dir.path().join("stderr.log")).unwrap();
    assert!(
        log.contains(r"LoadVoice failed for `/v/a\n[ERROR] forged line\r\n/b.json`"),
        "{log}"
    );
    assert!(
        !log.lines().any(|line| line.starts_with("[ERROR] forged")),
        "{log}"
    );
}

// ---------------------------------------------------------------- real voice

fn config_sample_rate(config: &std::path::Path) -> u32 {
    let text = std::fs::read_to_string(config).unwrap();
    let after = text
        .split("\"sample_rate\"")
        .nth(1)
        .expect("sample_rate in the voice config");
    let digits: String = after
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap()
}

fn expected_key(config: &std::path::Path) -> String {
    let canonical = config.canonicalize().unwrap();
    format!(
        "{:016x}",
        xxhash_rust::xxh3::xxh3_64(canonical.to_string_lossy().as_bytes())
    )
}

#[tokio::test]
async fn rule040_rule186_rule244_real_voice_descriptor_key_and_reuse() {
    let Some(config) = piper_voice() else { return };
    let server = start_allowing(&[&folder_of(&config)], &[]);
    let mut client = server.connect().await;
    let request = grpc::VoiceConfigLocation {
        path: config.display().to_string(),
    };
    let loaded = client
        .rpc
        .load_voice(client.req(request))
        .await
        .expect("the real voice must load")
        .into_inner();
    let key = loaded.voice_key.clone();
    assert_eq!(key.len(), 16);
    assert!(
        key.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')),
        "{key}"
    );
    assert_eq!(key, expected_key(&config));
    let audio = loaded.audio.expect("audio format");
    assert_eq!(
        (audio.sample_rate, audio.num_channels, audio.sample_width),
        (config_sample_rate(&config), 1, 2)
    );
    assert_eq!(
        loaded.synthesis_options.clone().unwrap().speaker.as_deref(),
        Some("Default")
    );
    assert!(loaded.supports_streaming_output.is_some());

    let info = client
        .rpc
        .get_voice_info(client.req(grpc::VoiceRef {
            voice_key: key.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info, loaded);

    // A second path to the same file (with a `..` hop) maps to the same key and loads nothing new.
    let parent = config.parent().unwrap();
    let hop = parent
        .join("..")
        .join(parent.canonicalize().unwrap().file_name().unwrap())
        .join(config.file_name().unwrap());
    let again = client
        .rpc
        .load_voice(client.req(grpc::VoiceConfigLocation {
            path: hop.display().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(again.voice_key, key);
}

#[tokio::test]
async fn rule041_rule187_options_set_over_grpc_are_visible_afterwards() {
    let Some(config) = piper_voice() else { return };
    let server = start_allowing(&[&folder_of(&config)], &[]);
    let mut client = server.connect().await;
    let loaded = client
        .rpc
        .load_voice(client.req(grpc::VoiceConfigLocation {
            path: config.display().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    let key = loaded.voice_key;
    let wanted = grpc::SynthesisSettings {
        length_scale: Some(1.5),
        noise_scale: Some(0.25),
        noise_w: Some(0.5),
        ..Default::default()
    };
    let set = grpc::VoiceSynthesisSettings {
        voice_key: key.clone(),
        synthesis_options: Some(wanted),
    };
    let after_set = client
        .rpc
        .set_synthesis_options(client.req(set))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        (
            after_set.length_scale,
            after_set.noise_scale,
            after_set.noise_w
        ),
        (Some(1.5), Some(0.25), Some(0.5))
    );
    let got = client
        .rpc
        .get_synthesis_options(client.req(grpc::VoiceRef { voice_key: key }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(got, after_set);
}

fn assert_wav(bytes: &[u8], rate: u32) {
    // Chunks are headerless little-endian s16 PCM, not a RIFF file.
    assert!(
        bytes.len() >= (rate as usize / 20) * 2,
        "chunk too short: {} bytes",
        bytes.len()
    );
    assert_eq!(bytes.len() % 2, 0, "odd PCM byte count");
    assert_ne!(&bytes[0..4], b"RIFF");
    assert!(bytes.iter().any(|b| *b != 0), "chunk is all zero bytes");
}

#[tokio::test]
async fn rule039_rule042_rule227_real_voice_synthesis_in_every_mode_and_realtime() {
    let Some(config) = piper_voice() else { return };
    let rate = config_sample_rate(&config);
    let server = start_allowing(&[&folder_of(&config)], &[]);
    let mut client = server.connect().await;
    let loaded = client
        .rpc
        .load_voice(client.req(grpc::VoiceConfigLocation {
            path: config.display().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    let text = "Hello there. This is a test.";
    for (mode, batch) in [
        (grpc::SynthesisMode::ModeUnspecified, None),
        (grpc::SynthesisMode::ModeLazy, None),
        (grpc::SynthesisMode::ModeParallel, None),
        (grpc::SynthesisMode::ModeBatched, Some(2)),
    ] {
        let request = grpc::SynthesisRequest {
            voice_key: loaded.voice_key.clone(),
            text: text.into(),
            synthesis_mode: mode as i32,
            batch_size: batch,
            prosody: Some(grpc::ProsodyControls {
                rate: Some(50),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut stream = client
            .rpc
            .synthesize_utterance(client.req(request))
            .await
            .unwrap()
            .into_inner();
        let mut chunks = 0;
        while let Some(chunk) = stream.message().await.unwrap() {
            assert_wav(&chunk.audio_bytes, rate);
            chunks += 1;
        }
        assert!(chunks >= 1, "{mode:?} produced no chunks");
    }
    let realtime = grpc::SynthesisRequest {
        voice_key: loaded.voice_key,
        text: text.into(),
        ..Default::default()
    };
    if loaded.supports_streaming_output != Some(true) {
        // A voice without streaming output fails the realtime RPC inside the stream.
        let status = stream_status(
            client
                .rpc
                .synthesize_utterance_realtime(client.req(realtime))
                .await,
        )
        .await;
        assert_status(
            &status,
            Code::Unimplemented,
            "Streaming synthesis is not supported for this model",
        );
        return;
    }
    let mut stream = client
        .rpc
        .synthesize_utterance_realtime(client.req(realtime))
        .await
        .unwrap()
        .into_inner();
    let mut chunks = 0;
    while let Some(chunk) = stream.message().await.unwrap() {
        assert_wav(&chunk.audio_bytes, rate);
        chunks += 1;
    }
    assert!(chunks >= 1);
}

#[tokio::test]
async fn rule131_rule186_the_voice_cap_refuses_a_second_distinct_voice() {
    let Some(config) = piper_voice() else { return };
    let dir = tempfile::tempdir().unwrap();
    let second = dir.path().join("model.onnx.json");
    std::fs::copy(&config, &second).unwrap();
    let model = config.with_file_name("model.onnx");
    let linked = dir.path().join("model.onnx");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&model, &linked).unwrap();
    #[cfg(not(unix))]
    std::fs::copy(&model, &linked).unwrap();
    let server = start_allowing(
        &[&folder_of(&config), dir.path()],
        &[("DENGJEN_GRPC_MAX_VOICES", "1")],
    );
    let mut client = server.connect().await;
    let first = client
        .rpc
        .load_voice(client.req(grpc::VoiceConfigLocation {
            path: config.display().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    let status = status_of(
        client
            .rpc
            .load_voice(client.req(grpc::VoiceConfigLocation {
                path: second.display().to_string(),
            }))
            .await,
    );
    assert_status(
        &status,
        Code::ResourceExhausted,
        "Too many loaded voices; the limit is 1",
    );
    // The already loaded voice is still served at the cap.
    let again = client
        .rpc
        .load_voice(client.req(grpc::VoiceConfigLocation {
            path: config.display().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(again.voice_key, first.voice_key);
}

// ---------------------------------------------------------------- catalogue and install

async fn catalogue_server(
    http: &FixtureHttp,
    extra: &[(&str, &str)],
) -> (Server, Client, tempfile::TempDir) {
    let scratch = tempfile::tempdir().unwrap();
    let vars = voice_manager_vars(http, scratch.path());
    let mut all = as_refs(&vars);
    all.extend_from_slice(extra);
    let server = Server::start(&all);
    let client = server.connect().await;
    (server, client, scratch)
}

#[tokio::test]
async fn rule135_rule245_list_before_fetch_is_failed_precondition() {
    let http = FixtureHttp::serve(voice_routes(b"abc"));
    let (_server, mut client, _scratch) = catalogue_server(&http, &[]).await;
    let status = status_of(
        client
            .rpc
            .list_voices(client.req(grpc::ListVoicesRequest::default()))
            .await,
    );
    assert_status(
        &status,
        Code::FailedPrecondition,
        "No voice catalogue is loaded; fetch it first",
    );
}

#[tokio::test]
async fn rule135_fetch_list_filter_install_and_remove_round_trip() {
    let http = FixtureHttp::serve(voice_routes(b"abc"));
    let (_server, mut client, _scratch) = catalogue_server(&http, &[]).await;
    let info = client
        .rpc
        .fetch_catalogue(client.req(grpc::Empty {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info.voice_count, 1);

    let expected = grpc::CatalogueVoice {
        key: VOICE_KEY.into(),
        name: "test".into(),
        language_code: "ku_TR".into(),
        language_family: "ku".into(),
        quality: "medium".into(),
        num_speakers: 1,
        total_bytes: 9,
    };
    for (filter, count) in [
        (None, 1),
        (Some("ku"), 1),
        (Some("ku-TR"), 1),
        (Some("  "), 1),
        (Some("en"), 0),
    ] {
        let request = grpc::ListVoicesRequest {
            language: filter.map(str::to_owned),
        };
        let listed = client
            .rpc
            .list_voices(client.req(request))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(listed.voices.len(), count, "filter {filter:?}");
        if count == 1 {
            assert_eq!(listed.voices[0], expected);
        }
    }

    let before = client
        .rpc
        .list_installed_voices(client.req(grpc::Empty {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!((before.voices.len(), before.damaged.len()), (0, 0));

    let mut stream = client
        .rpc
        .install_voice(client.req(grpc::InstallVoiceRequest {
            key: VOICE_KEY.into(),
        }))
        .await
        .unwrap()
        .into_inner();
    let mut last = None;
    let mut previous = 0;
    while let Some(progress) = stream.message().await.unwrap() {
        assert!(progress.done_bytes >= previous, "progress went backwards");
        assert_eq!(progress.total_bytes, 9);
        previous = progress.done_bytes;
        last = Some(progress);
    }
    let last = last.expect("at least one progress update");
    assert_eq!((last.done_bytes, last.total_bytes), (9, 9));

    let after = client
        .rpc
        .list_installed_voices(client.req(grpc::Empty {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(after.voices.len(), 1);
    assert_eq!(
        (
            after.voices[0].key.as_str(),
            after.voices[0].model_type.as_str(),
            after.voices[0].name.as_str()
        ),
        (VOICE_KEY, "piper", "test")
    );

    client
        .rpc
        .remove_voice(client.req(grpc::RemoveVoiceRequest {
            key: VOICE_KEY.into(),
        }))
        .await
        .unwrap();
    let gone = client
        .rpc
        .list_installed_voices(client.req(grpc::Empty {}))
        .await
        .unwrap()
        .into_inner();
    assert!(gone.voices.is_empty());
    let status = status_of(
        client
            .rpc
            .remove_voice(client.req(grpc::RemoveVoiceRequest {
                key: VOICE_KEY.into(),
            }))
            .await,
    );
    assert_status(
        &status,
        Code::NotFound,
        &format!("Voice not installed: {VOICE_KEY}"),
    );
}

#[tokio::test]
async fn rule245_install_of_an_unknown_or_invalid_key() {
    let http = FixtureHttp::serve(voice_routes(b"abc"));
    let (_server, mut client, _scratch) = catalogue_server(&http, &[]).await;
    client
        .rpc
        .fetch_catalogue(client.req(grpc::Empty {}))
        .await
        .unwrap();
    let unknown = grpc::InstallVoiceRequest {
        key: "ku_TR-nope-medium".into(),
    };
    let status = stream_status(client.rpc.install_voice(client.req(unknown)).await).await;
    assert_status(&status, Code::NotFound, "Unknown voice: ku_TR-nope-medium");
    let invalid = grpc::InstallVoiceRequest {
        key: "../escape".into(),
    };
    let status = stream_status(client.rpc.install_voice(client.req(invalid)).await).await;
    assert_status(
        &status,
        Code::InvalidArgument,
        "Invalid voice key: ../escape",
    );
}

#[tokio::test]
async fn rule136_a_catalogued_voice_over_the_size_limit_is_refused_before_download() {
    let http = FixtureHttp::serve(voice_routes(b"abc"));
    let (_server, mut client, _scratch) =
        catalogue_server(&http, &[("DENGJEN_GRPC_MAX_VOICE_BYTES", "8")]).await;
    client
        .rpc
        .fetch_catalogue(client.req(grpc::Empty {}))
        .await
        .unwrap();
    let status = stream_status(
        client
            .rpc
            .install_voice(client.req(grpc::InstallVoiceRequest {
                key: VOICE_KEY.into(),
            }))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::ResourceExhausted,
        &format!("Voice {VOICE_KEY} is 9 bytes; the limit is 8 bytes"),
    );
}

async fn install_fixture_voice(client: &mut Client) {
    client
        .rpc
        .fetch_catalogue(client.req(grpc::Empty {}))
        .await
        .unwrap();
    let request = client.req(grpc::InstallVoiceRequest {
        key: VOICE_KEY.into(),
    });
    let mut progress = client
        .rpc
        .install_voice(request)
        .await
        .unwrap()
        .into_inner();
    while progress.message().await.unwrap().is_some() {}
}

async fn installed_and_damaged(client: &mut Client) -> (Vec<String>, Vec<String>) {
    let request = client.req(grpc::Empty {});
    let listed = client.rpc.list_installed_voices(request).await.unwrap();
    let listed = listed.into_inner();
    let installed = listed.voices.into_iter().map(|voice| voice.key).collect();
    (installed, listed.damaged)
}

#[tokio::test]
async fn a_voice_exactly_at_the_size_limit_installs() {
    let http = FixtureHttp::serve(voice_routes(b"abc"));
    let (_server, mut client, _scratch) =
        catalogue_server(&http, &[("DENGJEN_GRPC_MAX_VOICE_BYTES", "9")]).await;
    install_fixture_voice(&mut client).await;
    assert_eq!(
        installed_and_damaged(&mut client).await,
        (vec![VOICE_KEY.to_owned()], vec![])
    );
}

#[tokio::test]
async fn a_voice_that_lost_its_model_is_listed_as_damaged() {
    let http = FixtureHttp::serve(voice_routes(b"abc"));
    let (_server, mut client, scratch) = catalogue_server(&http, &[]).await;
    install_fixture_voice(&mut client).await;
    let voice_dir = scratch.path().join("voices/piper").join(VOICE_KEY);
    std::fs::remove_file(voice_dir.join("a.onnx")).unwrap();
    assert_eq!(
        installed_and_damaged(&mut client).await,
        (vec![], vec![VOICE_KEY.to_owned()])
    );
}

#[tokio::test]
async fn rule245_a_file_that_fails_its_digest_is_data_loss() {
    let http = FixtureHttp::serve(voice_routes(b"abd"));
    let (_server, mut client, _scratch) = catalogue_server(&http, &[]).await;
    client
        .rpc
        .fetch_catalogue(client.req(grpc::Empty {}))
        .await
        .unwrap();
    let status = stream_final_status(
        client
            .rpc
            .install_voice(client.req(grpc::InstallVoiceRequest {
                key: VOICE_KEY.into(),
            }))
            .await,
    )
    .await;
    assert_status(
        &status,
        Code::DataLoss,
        "A downloaded voice file failed verification",
    );
}

#[tokio::test]
async fn rule245_an_unreachable_catalogue_is_unavailable() {
    let dead_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let scratch = tempfile::tempdir().unwrap();
    let voices = scratch.path().join("voices").display().to_string();
    let catalogue = format!("http://127.0.0.1:{dead_port}/voices.json");
    let files = format!("http://127.0.0.1:{dead_port}/files");
    let server = Server::start(&[
        ("DENGJEN_GRPC_VOICES_DIR", &voices),
        ("DENGJEN_GRPC_VOICES_CATALOGUE_URL", &catalogue),
        ("DENGJEN_GRPC_VOICES_FILES_BASE_URL", &files),
    ]);
    let mut client = server.connect().await;
    let status = status_of(client.rpc.fetch_catalogue(client.req(grpc::Empty {})).await);
    assert_status(
        &status,
        Code::Unavailable,
        "Could not reach the voice server",
    );
}

#[tokio::test]
async fn rule245_a_catalogue_that_is_not_valid_is_failed_precondition() {
    let routes = HashMap::from([("/voices.json".to_owned(), b"not json".to_vec())]);
    let http = FixtureHttp::serve(routes);
    let (_server, mut client, _scratch) = catalogue_server(&http, &[]).await;
    let status = status_of(client.rpc.fetch_catalogue(client.req(grpc::Empty {})).await);
    assert_status(
        &status,
        Code::FailedPrecondition,
        "The voice catalogue is invalid or has no valid signature",
    );
}
