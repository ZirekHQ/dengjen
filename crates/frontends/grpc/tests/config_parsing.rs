//! In-process tests of the pure configuration and mapping functions.

use dengjen_tts_core::DengjenError;
use dengjen_tts_grpc::auth::{
    AuthConfigError, Authenticator, ALLOW_UNAUTHENTICATED_VAR, AUTH_TOKEN_VAR,
};
use dengjen_tts_grpc::error::GrpcError;
use dengjen_tts_grpc::limits::Limits;
use dengjen_tts_grpc::recognition::{
    load_transcriber, pcm_s16le_to_f32, RecognitionError, SttConfig,
};
use dengjen_tts_grpc::startup::{listen_port, listening_announcement, DEFAULT_PORT};
use dengjen_tts_grpc::voice_key_of;
use dengjen_tts_grpc::voice_roots::{vetted_config, VoiceRoots, MAX_CONFIG_BYTES, VOICE_ROOTS_VAR};
use dengjen_tts_grpc::voices::{
    voice_status, voices_config_from_lookup, MODEL_TYPE_VAR, VOICES_DIR_VAR,
};
use dengjen_voices::VoiceError;
use std::collections::HashMap;
use std::path::PathBuf;
use tonic::{Code, Request};

fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name| map.get(name).cloned()
}

// ---- voice manager

#[test]
fn the_stt_model_type_needs_only_the_directory() {
    let dir = (VOICES_DIR_VAR, "/fake/voices");
    let config = voices_config_from_lookup(lookup(&[dir, (MODEL_TYPE_VAR, "stt")]))
        .unwrap()
        .unwrap();
    assert_eq!(config.voices_dir, PathBuf::from("/fake/voices"));
    assert_eq!(config.model_type, "stt");

    let refused = voices_config_from_lookup(lookup(&[dir, (MODEL_TYPE_VAR, "kokoro")]));
    assert!(refused.is_err());
}

// ---- limits

#[test]
fn rule224_defaults() {
    let l = Limits::from_lookup(lookup(&[])).unwrap();
    assert_eq!(
        (
            l.max_voices,
            l.max_text_bytes,
            l.max_concurrent_synthesis,
            l.max_concurrent_recognition
        ),
        (16, 65536, 4, 1)
    );
    assert_eq!(
        (
            l.max_message_bytes,
            l.max_concurrent_installs,
            l.max_voice_bytes
        ),
        (16 * 1024 * 1024, 1, 1 << 30)
    );
    assert_eq!(l, Limits::default());
}

#[test]
fn rule224_blank_keeps_default_and_set_value_is_trimmed() {
    let l = Limits::from_lookup(lookup(&[
        ("DENGJEN_GRPC_MAX_VOICES", "   "),
        ("DENGJEN_GRPC_MAX_TEXT_BYTES", " 10 "),
    ]))
    .unwrap();
    assert_eq!((l.max_voices, l.max_text_bytes), (16, 10));
}

#[test]
fn rule224_unusable_values_are_rejected_with_the_raw_text() {
    for (var, raw) in [
        ("DENGJEN_GRPC_MAX_VOICES", "abc"),
        ("DENGJEN_GRPC_MAX_TEXT_BYTES", "0"),
        ("DENGJEN_GRPC_MAX_MESSAGE_BYTES", "-5"),
        ("DENGJEN_GRPC_MAX_VOICE_BYTES", " 1.5 "),
    ] {
        let error = Limits::from_lookup(lookup(&[(var, raw)])).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("{var} must be a positive whole number, got `{raw}`")
        );
    }
}

#[test]
fn rule224_slot_counts_above_the_semaphore_maximum_are_rejected() {
    let too_many = (tokio::sync::Semaphore::MAX_PERMITS + 1).to_string();
    for var in [
        "DENGJEN_GRPC_MAX_CONCURRENT_SYNTHESIS",
        "DENGJEN_GRPC_MAX_CONCURRENT_RECOGNITION",
        "DENGJEN_GRPC_MAX_CONCURRENT_INSTALLS",
    ] {
        let error = Limits::from_lookup(lookup(&[(var, &too_many)])).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "{var} must be at most {}, got `{too_many}`",
                tokio::sync::Semaphore::MAX_PERMITS
            )
        );
    }
}

// ---- port

#[test]
fn rule189_port_parsing() {
    assert_eq!(DEFAULT_PORT, 49314);
    assert_eq!(listen_port(lookup(&[])).unwrap(), 49314);
    assert_eq!(
        listen_port(lookup(&[("DENGJEN_GRPC_SERVER_PORT", "  ")])).unwrap(),
        49314
    );
    assert_eq!(
        listen_port(lookup(&[("DENGJEN_GRPC_SERVER_PORT", "0")])).unwrap(),
        0
    );
    assert_eq!(
        listen_port(lookup(&[("DENGJEN_GRPC_SERVER_PORT", "65535")])).unwrap(),
        65535
    );
    let error = listen_port(lookup(&[("DENGJEN_GRPC_SERVER_PORT", "65536")])).unwrap_err();
    assert_eq!(
        error.to_string(),
        "DENGJEN_GRPC_SERVER_PORT must be a port number from 0 to 65535, got `65536`"
    );
}

#[test]
fn rule189_listening_announcement_format() {
    assert_eq!(
        listening_announcement(51234),
        "DENGJEN_GRPC_LISTENING port=51234"
    );
}

// ---- authentication

fn auth(pairs: &[(&str, &str)]) -> Result<Authenticator, AuthConfigError> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Authenticator::from_lookup(|name| Ok(map.get(name).cloned()))
}

fn with_header(value: Option<&str>) -> Request<()> {
    let mut request = Request::new(());
    if let Some(value) = value {
        request
            .metadata_mut()
            .insert("authorization", value.parse().unwrap());
    }
    request
}

#[test]
fn rule210_configuration_outcomes_and_messages() {
    assert_eq!(auth(&[]).unwrap_err(), AuthConfigError::MissingToken);
    assert_eq!(
        auth(&[(AUTH_TOKEN_VAR, "  \t ")]).unwrap_err(),
        AuthConfigError::MissingToken
    );
    assert!(!auth(&[(ALLOW_UNAUTHENTICATED_VAR, "1")])
        .unwrap()
        .is_enforcing());
    assert_eq!(
        auth(&[(ALLOW_UNAUTHENTICATED_VAR, "yes")]).unwrap_err(),
        AuthConfigError::InvalidOptOut
    );
    assert_eq!(
        auth(&[
            (AUTH_TOKEN_VAR, "fake-test-token-0000-padding-0000"),
            (ALLOW_UNAUTHENTICATED_VAR, "yes")
        ])
        .unwrap_err(),
        AuthConfigError::InvalidOptOut
    );
    assert!(auth(&[
        (AUTH_TOKEN_VAR, "fake-test-token-0000-padding-0000"),
        (ALLOW_UNAUTHENTICATED_VAR, "1")
    ])
    .unwrap()
    .is_enforcing());
    for token in ["two words", "tab\tinside", "nul\u{0}", "s\u{eb}cret"] {
        assert_eq!(
            auth(&[(AUTH_TOKEN_VAR, token)]).unwrap_err(),
            AuthConfigError::NotVisibleAscii
        );
    }
    assert_eq!(
        AuthConfigError::InvalidOptOut.to_string(),
        "DENGJEN_GRPC_ALLOW_UNAUTHENTICATED must be 1 or unset"
    );
    assert_eq!(
        AuthConfigError::NotVisibleAscii.to_string(),
        "DENGJEN_GRPC_AUTH_TOKEN must contain only visible ASCII characters"
    );
    assert_eq!(
        AuthConfigError::NotUtf8(AUTH_TOKEN_VAR).to_string(),
        "DENGJEN_GRPC_AUTH_TOKEN is not valid UTF-8"
    );
}

#[test]
fn a_token_shorter_than_32_characters_stops_startup() {
    let short = "a".repeat(31);
    let error = auth(&[(AUTH_TOKEN_VAR, short.as_str())]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "DENGJEN_GRPC_AUTH_TOKEN must be at least 32 characters"
    );
    let long_enough = "a".repeat(32);
    assert!(auth(&[(AUTH_TOKEN_VAR, long_enough.as_str())])
        .unwrap()
        .is_enforcing());
}

#[test]
fn rule210_interceptor_accepts_only_the_exact_bearer_token() {
    let enforcing = auth(&[(AUTH_TOKEN_VAR, "fake-test-token-0000-padding-0000")]).unwrap();
    for ok in [
        "Bearer fake-test-token-0000-padding-0000",
        "bearer fake-test-token-0000-padding-0000",
        "BEARER  fake-test-token-0000-padding-0000",
    ] {
        assert!(enforcing.intercept(with_header(Some(ok))).is_ok(), "{ok}");
    }
    for bad in [
        None,
        Some("Bearer wrong"),
        Some("Basic fake-test-token-0000-padding-0000"),
        Some("fake-test-token-0000-padding-0000"),
        Some("Bearer "),
    ] {
        let status = enforcing.intercept(with_header(bad)).unwrap_err();
        assert_eq!(
            (status.code(), status.message()),
            (Code::Unauthenticated, "Missing or invalid credentials"),
            "{bad:?}"
        );
    }
    let open = auth(&[(ALLOW_UNAUTHENTICATED_VAR, "1")]).unwrap();
    assert!(open.intercept(with_header(None)).is_ok());
}

// ---- voice roots

#[test]
fn rule093_roots_vetting() {
    let dir = tempfile::tempdir().unwrap();
    let (allowed, evil) = (dir.path().join("voices"), dir.path().join("voices-evil"));
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&evil).unwrap();
    let inside = allowed.join("v.json");
    let sibling = evil.join("v.json");
    std::fs::write(&inside, "{}").unwrap();
    std::fs::write(&sibling, "{}").unwrap();
    let joined = std::env::join_paths([&allowed])
        .unwrap()
        .into_string()
        .unwrap();
    let roots = VoiceRoots::from_lookup(lookup(&[(VOICE_ROOTS_VAR, &joined)])).unwrap();
    let vetted = vetted_config(&inside, &roots).unwrap();
    assert_eq!(vetted.path, inside.canonicalize().unwrap());
    assert_eq!(vetted.contents, b"{}");
    let refused = vetted_config(&sibling, &roots).unwrap_err();
    assert_eq!(
        refused,
        "outside the directories in DENGJEN_GRPC_VOICE_ROOTS"
    );
    assert_eq!(
        vetted_config(&allowed, &roots).unwrap_err(),
        "not a regular file"
    );
    let big = allowed.join("big.json");
    std::fs::write(&big, vec![b' '; MAX_CONFIG_BYTES as usize + 1]).unwrap();
    assert_eq!(
        vetted_config(&big, &roots).unwrap_err(),
        format!(
            "{} bytes exceeds the {MAX_CONFIG_BYTES} byte limit",
            MAX_CONFIG_BYTES + 1
        )
    );
    assert!(vetted_config(&allowed.join("none.json"), &roots)
        .unwrap_err()
        .starts_with("cannot resolve the path: "));
}

fn roots_at(root: &std::path::Path) -> VoiceRoots {
    let joined = std::env::join_paths([root]).unwrap();
    VoiceRoots::from_lookup(lookup(&[(VOICE_ROOTS_VAR, joined.to_str().unwrap())])).unwrap()
}

#[test]
fn dot_dot_segments_cannot_leave_a_root() {
    let dir = tempfile::tempdir().unwrap();
    let (voices, other) = (dir.path().join("voices"), dir.path().join("other"));
    std::fs::create_dir_all(&voices).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("v.json"), "{}").unwrap();
    let sneaky = voices.join("..").join("other").join("v.json");

    assert_eq!(
        vetted_config(&sneaky, &roots_at(&voices)).unwrap_err(),
        "outside the directories in DENGJEN_GRPC_VOICE_ROOTS"
    );
}

/// Any other error text means that the path was resolved, which contacts the server it names.
#[cfg(windows)]
#[test]
fn a_network_or_device_path_outside_the_roots_is_refused_before_it_is_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let managed = VoiceRoots::default().or_managed(Some(dir.path().to_path_buf()));
    let paths = [
        r"\\127.0.0.1\dengjen-no-such-share\v.json",
        "//127.0.0.1/dengjen-no-such-share/v.json",
        r"\\?\UNC\127.0.0.1\dengjen-no-such-share\v.json",
        r"\??\UNC\127.0.0.1\dengjen-no-such-share\v.json",
        r"\\.\UNC\127.0.0.1\dengjen-no-such-share\v.json",
        r"\\.\pipe\dengjen-no-such-pipe",
        r"\\127.0.0.1",
    ];
    for path in paths.map(std::path::Path::new) {
        assert_eq!(
            vetted_config(path, &roots_at(dir.path())).unwrap_err(),
            "outside the directories in DENGJEN_GRPC_VOICE_ROOTS",
            "{path:?}"
        );
        assert_eq!(
            vetted_config(path, &managed).unwrap_err(),
            "outside the voices directory; set DENGJEN_GRPC_VOICE_ROOTS to allow other paths",
            "{path:?}"
        );
    }
}

#[cfg(windows)]
#[test]
fn open_loading_still_resolves_a_network_path() {
    let path = std::path::Path::new(r"\\127.0.0.1\dengjen-no-such-share\v.json");
    assert!(vetted_config(path, &VoiceRoots::default())
        .unwrap_err()
        .starts_with("cannot resolve the path: "));
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_a_root_cannot_point_outside_it() {
    let dir = tempfile::tempdir().unwrap();
    let (voices, target) = (dir.path().join("voices"), dir.path().join("v.json"));
    std::fs::create_dir_all(&voices).unwrap();
    std::fs::write(&target, "{}").unwrap();
    let link = voices.join("v.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    assert_eq!(
        vetted_config(&link, &roots_at(&voices)).unwrap_err(),
        "outside the directories in DENGJEN_GRPC_VOICE_ROOTS"
    );
}

#[test]
fn rule093_roots_configuration() {
    assert_eq!(
        VoiceRoots::from_lookup(lookup(&[])).unwrap(),
        VoiceRoots::default()
    );
    assert_eq!(
        VoiceRoots::from_lookup(lookup(&[(VOICE_ROOTS_VAR, "  ")]))
            .unwrap()
            .describe(),
        "any path"
    );
    let missing: PathBuf = tempfile::tempdir().unwrap().path().join("gone");
    let error =
        VoiceRoots::from_lookup(lookup(&[(VOICE_ROOTS_VAR, &missing.display().to_string())]))
            .unwrap_err();
    assert_eq!(
        error,
        format!(
            "DENGJEN_GRPC_VOICE_ROOTS entry `{}` is not an existing directory",
            missing.display()
        )
    );
}

// ---- PCM

#[test]
fn rule043_pcm_conversion() {
    assert_eq!(
        pcm_s16le_to_f32(&[0x00, 0x40, 0x00, 0xC0]),
        Ok(vec![0.5, -0.5])
    );
    assert_eq!(pcm_s16le_to_f32(&[0x00, 0x80]).unwrap(), vec![-1.0]);
    let max = pcm_s16le_to_f32(&[0xFF, 0x7F]).unwrap()[0];
    assert_eq!(max, 32767.0 / 32768.0);
    assert_eq!(pcm_s16le_to_f32(&[]), Ok(vec![]));
    assert_eq!(
        pcm_s16le_to_f32(&[0, 1, 2]),
        Err(RecognitionError::InvalidAudio(
            "PCM byte count must be even".to_string()
        ))
    );
}

// ---- key

#[test]
fn rule040_voice_key_is_16_lowercase_hex_and_deterministic() {
    let key = voice_key_of(std::path::Path::new("/v/a.onnx.json"));
    assert_eq!(key.len(), 16);
    assert!(key.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    assert_eq!(
        key,
        format!("{:016x}", xxhash_rust::xxh3::xxh3_64(b"/v/a.onnx.json"))
    );
    assert_ne!(key, voice_key_of(std::path::Path::new("/v/b.onnx.json")));
}

// ---- error mapping, voice statuses

#[test]
fn rule223_engine_errors_map_to_statuses_with_the_category_message_only() {
    let cases = [
        (
            DengjenError::FailedToLoadResource("x".into()),
            Code::Aborted,
        ),
        (DengjenError::PhonemizationError("x".into()), Code::Aborted),
        (DengjenError::InferenceError("x".into()), Code::Internal),
        (
            DengjenError::InvalidConfiguration("x".into()),
            Code::InvalidArgument,
        ),
        (
            DengjenError::UnsupportedOperation("x".into()),
            Code::Unimplemented,
        ),
        (DengjenError::OperationError("x".into()), Code::Unknown),
    ];
    for (error, code) in cases {
        let message = error.message().to_owned();
        let status: tonic::Status = GrpcError::Engine(error).into();
        assert_eq!((status.code(), status.message()), (code, message.as_str()));
    }
    let caused = DengjenError::InferenceError("category".into())
        .with_source(std::io::Error::other("/secret/path detail"));
    let status: tonic::Status = GrpcError::from(caused).into();
    assert_eq!(status.code(), Code::Internal);
    assert!(
        !status.message().contains("/secret"),
        "{}",
        status.message()
    );
}

#[test]
fn rule223_domain_errors_keep_their_message() {
    type Build = fn(String) -> GrpcError;
    let cases: [(Build, Code); 5] = [
        (GrpcError::VoiceNotFound, Code::NotFound),
        (GrpcError::InvalidArgument, Code::InvalidArgument),
        (GrpcError::ResourceExhausted, Code::ResourceExhausted),
        (GrpcError::FailedPrecondition, Code::FailedPrecondition),
        (GrpcError::Unimplemented, Code::Unimplemented),
    ];
    for (build, code) in cases {
        let status = tonic::Status::from(build("m".into()));
        assert_eq!((status.code(), status.message()), (code, "m"));
    }
}

#[test]
fn rule245_voice_store_errors_map_to_client_categories() {
    let p = || PathBuf::from("/secret/x");
    let cases: Vec<(VoiceError, Code, &str)> = vec![
        (
            VoiceError::Busy("k".into()),
            Code::Aborted,
            "Voice k is being changed by another request",
        ),
        (
            VoiceError::UnknownVoice("k".into()),
            Code::NotFound,
            "Unknown voice: k",
        ),
        (
            VoiceError::NotInstalled("k".into()),
            Code::NotFound,
            "Voice not installed: k",
        ),
        (
            VoiceError::InvalidKey("k".into()),
            Code::InvalidArgument,
            "Invalid voice key: k",
        ),
        (
            VoiceError::NoCatalogue,
            Code::FailedPrecondition,
            "No voice catalogue is loaded; fetch it first",
        ),
        (
            VoiceError::CatalogueParse("/secret".into()),
            Code::FailedPrecondition,
            "The voice catalogue is invalid or has no valid signature",
        ),
        (
            VoiceError::UnsafePath("/secret".into()),
            Code::FailedPrecondition,
            "The voice catalogue is invalid or has no valid signature",
        ),
        (
            VoiceError::OlderCatalogue("/secret".into()),
            Code::FailedPrecondition,
            "The voice catalogue is older than the one already downloaded",
        ),
        (
            VoiceError::UnsupportedPhonemeType {
                key: "k".into(),
                phoneme_type: "rules".into(),
            },
            Code::FailedPrecondition,
            "Voice k needs the phoneme type `rules`, which Dengjen does not support",
        ),
        (
            VoiceError::Network("/secret".into()),
            Code::Unavailable,
            "Could not reach the voice server",
        ),
        (
            VoiceError::DigestMismatch(p()),
            Code::DataLoss,
            "A downloaded voice file failed verification",
        ),
        (
            VoiceError::SizeMismatch(p()),
            Code::DataLoss,
            "A downloaded voice file failed verification",
        ),
        (
            VoiceError::Cancelled,
            Code::Cancelled,
            "Voice request cancelled",
        ),
        (
            VoiceError::Io(p(), std::io::ErrorKind::NotFound),
            Code::Internal,
            "Voice storage error",
        ),
    ];
    for (error, code, message) in cases {
        let status = voice_status(error);
        assert_eq!((status.code(), status.message()), (code, message));
    }
}

// ---- secrets and model digests

#[test]
fn authenticator_debug_output_never_contains_the_token() {
    let authenticator = Authenticator::from_lookup(|name| {
        Ok((name == AUTH_TOKEN_VAR).then(|| "fake-test-token-0000-padding-0000".to_owned()))
    })
    .unwrap();

    let shown = format!("{authenticator:?}");

    assert!(
        !shown.contains("fake-test-token-0000-padding-0000"),
        "{shown}"
    );
    assert!(shown.contains("enforcing: true"), "{shown}");
}

fn load_error(model_dir: &std::path::Path, sha256: &str) -> String {
    let config = SttConfig {
        model_dir: model_dir.to_path_buf(),
        sha256: sha256.to_owned(),
        tokens_sha256: "0".repeat(64),
    };
    load_transcriber(Some(config)).err().unwrap()
}

#[test]
fn no_recognition_config_loads_no_transcriber() {
    assert!(matches!(load_transcriber(None), Ok(None)));
}

#[cfg(not(feature = "stt"))]
#[test]
fn a_recognition_config_in_a_build_without_stt_is_an_error() {
    let error = load_error(std::path::Path::new("/m"), "ab");
    assert_eq!(
        error,
        "DENGJEN_GRPC_STT_MODEL_DIR is set but this build lacks the `stt` feature"
    );
}

#[cfg(feature = "stt")]
#[test]
fn a_recognition_model_that_fails_its_digest_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(dengjen_stt::MODEL_FILE), b"not a model").unwrap();
    let error = load_error(dir.path(), &"0".repeat(64));
    assert!(error.contains("checksum mismatch"), "{error}");
}

#[cfg(feature = "stt")]
#[test]
fn tampered_recognition_tokens_are_refused_when_the_model_matches() {
    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(dengjen_stt::MODEL_FILE), b"").unwrap();
    std::fs::write(dir.path().join(dengjen_stt::TOKENS_FILE), b"tampered").unwrap();
    let error = load_error(dir.path(), EMPTY_SHA256);
    assert!(error.contains("checksum mismatch"), "{error}");
    assert!(error.contains(dengjen_stt::TOKENS_FILE), "{error}");
}

#[cfg(feature = "stt")]
#[test]
fn a_missing_recognition_model_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let error = load_error(dir.path(), &"0".repeat(64));
    assert!(error.contains(dengjen_stt::MODEL_FILE), "{error}");
}

/// Needs `DENGJEN_STT_MODEL_DIR`, a directory `Recognizer::new` accepts.
#[cfg(feature = "stt")]
#[test]
fn the_real_recognizer_rejects_unusable_audio_as_invalid() {
    use dengjen_tts_grpc::recognition::Transcriber;
    let Some(model_dir) = std::env::var_os("DENGJEN_STT_MODEL_DIR") else {
        println!("SKIP real-model test: DENGJEN_STT_MODEL_DIR is not set");
        return;
    };
    let recognizer =
        dengjen_stt::Recognizer::new(std::path::Path::new(&model_dir), Default::default()).unwrap();
    for (samples, rate) in [
        (vec![], 16_000),
        (vec![0.0; 100], 16_000),
        (vec![0.0; 1600], 0),
    ] {
        let outcome = Transcriber::transcribe(&recognizer, &samples, rate);
        assert!(
            matches!(outcome, Err(RecognitionError::InvalidAudio(_))),
            "{outcome:?}"
        );
    }
}
