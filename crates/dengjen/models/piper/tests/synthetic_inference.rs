use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tracing_test::traced_test;

fn phoneme_id_map_json() -> &'static str {
    r#"{"^": [1], "$": [2], "_": [3], "t": [4], "ɛ": [5], "s": [6]}"#
}

fn synthetic_model_config_json(speaker_id_map: &str) -> String {
    format!(
        r#"{{
            "key": null,
            "language": {{"code": "en-US"}},
            "audio": {{"sample_rate": 22050, "quality": null}},
            "num_speakers": 1,
            "speaker_id_map": {speaker_id_map},
            "streaming": false,
            "espeak": {{"voice": "en-us"}},
            "inference": {{"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8}},
            "num_symbols": 8,
            "phoneme_map": {{}},
            "phoneme_id_map": {phoneme_map},
            "phoneme_type": "text",
            "hop_length": 256
        }}"#,
        phoneme_map = phoneme_id_map_json(),
        speaker_id_map = speaker_id_map,
    )
}

/// Loads a real (synthetic-fixture) `VitsModel` -- exercises the same config/session
/// wiring as `dengjen_tts_piper::from_config_path` without needing a real trained voice.
fn load_synthetic_model(dir_name: &str) -> Arc<dyn dengjen_tts_core::DengjenModel + Send + Sync> {
    load_synthetic_model_with_speaker_map(dir_name, r#"{"default": 0}"#)
}

fn load_synthetic_model_with_speaker_map(
    dir_name: &str,
    speaker_id_map: &str,
) -> Arc<dyn dengjen_tts_core::DengjenModel + Send + Sync> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture_path = manifest_dir.join("tests/fixtures/synthetic_piper_batch.onnx");

    let dir = std::env::temp_dir().join(dir_name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&fixture_path, dir.join("model.onnx")).unwrap();
    let config_path = dir.join("model.onnx.json");
    std::fs::write(&config_path, synthetic_model_config_json(speaker_id_map)).unwrap();

    let model = dengjen_tts_piper::from_config_path(&config_path)
        .expect("failed to load synthetic Piper model");
    std::fs::remove_dir_all(&dir).ok();
    model
}

/// Loads the synthetic encoder/decoder pair as a streaming (`VitsStreamingModel`) voice. The
/// synthetic encoder always emits 200 mel frames and the decoder 256 samples per frame.
fn load_synthetic_streaming_model(
    dir_name: &str,
) -> Arc<dyn dengjen_tts_core::DengjenModel + Send + Sync> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = std::env::temp_dir().join(dir_name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        fixtures.join("synthetic_piper_encoder.onnx"),
        dir.join("encoder.onnx"),
    )
    .unwrap();
    std::fs::copy(
        fixtures.join("synthetic_piper_decoder.onnx"),
        dir.join("decoder.onnx"),
    )
    .unwrap();
    let config_path = dir.join("model.onnx.json");
    std::fs::write(
        &config_path,
        synthetic_model_config_json(r#"{"default": 0}"#)
            .replace(r#""streaming": false"#, r#""streaming": true"#),
    )
    .unwrap();

    let model = dengjen_tts_piper::from_config_path(&config_path)
        .expect("failed to load synthetic streaming Piper model");
    std::fs::remove_dir_all(&dir).ok();
    model
}

/// `stream_synthesis` raises a small `chunk_padding` to the decoder context floor of 20 frames,
/// and a `chunk_size` below that to the padding. Over the fixture's 200 frames that gives kept
/// chunks of 20, 60 and 120 frames; forwarding the requested padding of 3 would give 20, 43, 63
/// and 74, and an unclamped `chunk_size` of 10 would slice from before frame 0.
#[test]
fn stream_synthesis_raises_small_padding_and_chunk_size_to_the_decoder_context() {
    let model =
        load_synthetic_streaming_model("dengjen_piper_synthetic_streaming_padding_floor_test");
    for chunk_size in [20, 10] {
        let lengths: Vec<usize> = model
            .stream_synthesis(
                "tɛst".to_string(),
                chunk_size,
                3,
                dengjen_tts_core::CancellationToken::new(),
            )
            .expect("stream_synthesis should start")
            .map(|chunk| chunk.expect("chunk should decode").len())
            .collect();
        assert_eq!(
            lengths,
            [20, 60, 120].map(|frames| frames * 256),
            "chunk_size {chunk_size}, requested padding 3"
        );
    }
}

/// Loads an OpenJTalk streaming voice whose encoder reads `prosody_features`.
fn load_synthetic_prosody_streaming_model(
    dir_name: &str,
) -> Arc<dyn dengjen_tts_core::DengjenModel + Send + Sync> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = std::env::temp_dir().join(format!("{dir_name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (fixture, name) in [
        ("synthetic_piper_prosody_encoder.onnx", "encoder.onnx"),
        ("synthetic_piper_upsampling_decoder.onnx", "decoder.onnx"),
    ] {
        std::fs::copy(fixtures.join(fixture), dir.join(name)).unwrap();
    }
    let config_path = dir.join("model.onnx.json");
    let config_json = r#"{
        "language": {"code": "ja_JP"},
        "audio": {"sample_rate": 22050, "quality": null},
        "num_speakers": 1,
        "speaker_id_map": {},
        "streaming": true,
        "inference": {"noise_scale": 0.4, "length_scale": 1.0, "noise_w": 0.5},
        "phoneme_type": "openjtalk",
        "phoneme_id_map": {"_": [0], "^": [1], "$": [2], "k": [32], "o": [14]}
    }"#;
    std::fs::write(&config_path, config_json).unwrap();

    let model = dengjen_tts_piper::from_config_path(&config_path)
        .expect("failed to load synthetic prosody streaming Piper model");
    std::fs::remove_dir_all(&dir).ok();
    model
}

#[test]
fn streamed_audio_matches_one_shot_audio_for_a_voice_with_prosody_features() {
    let model = load_synthetic_prosody_streaming_model("dengjen_piper_prosody_streaming_test");
    let phonemes = "^ko$\t0,0,0;-1,1,2;0,2,2;0,0,0".to_string();

    let one_shot = model
        .speak_one_sentence(phonemes.clone())
        .expect("one-shot synthesis with prosody should succeed")
        .samples
        .into_vec();
    let chunks: Vec<Vec<f32>> = model
        .stream_synthesis(phonemes, 20, 3, dengjen_tts_core::CancellationToken::new())
        .expect("stream_synthesis should start")
        .map(|chunk| chunk.expect("chunk should decode").into_vec())
        .collect();

    // Frame `i` of the fixture holds `i` plus the sum of the prosody rows in `phonemes`.
    let expected: Vec<f32> = (0..200)
        .flat_map(|frame| std::iter::repeat_n((frame + 6) as f32, 256))
        .collect();
    assert!(chunks.len() > 1, "the sentence must be streamed in chunks");
    assert!(one_shot == expected, "one-shot audio ignores the prosody");
    assert!(chunks.concat() == expected, "streamed audio differs");
}

#[traced_test]
#[test]
fn speak_one_sentence_synthesizes_against_the_synthetic_fixture() {
    let model = load_synthetic_model("dengjen_piper_synthetic_speak_one_sentence_test");
    let audio = model
        .speak_one_sentence("t".to_string())
        .expect("synthesis against synthetic fixture failed");
    assert_eq!(audio.info.sample_rate, 22050);
    assert!(!audio.samples.into_vec().is_empty());
    assert!(logs_contain("speak_one_sentence"));
}

#[test]
fn an_interrupt_with_nothing_running_stops_nothing_and_does_not_stick() {
    let model = load_synthetic_model("dengjen_piper_synthetic_interrupt_idle_test");
    assert!(!model.interrupt());
    // Each inference has its own run options, so an earlier interrupt cannot cancel a later one.
    let audio = model
        .speak_one_sentence("t".to_string())
        .expect("synthesis after an idle interrupt failed");
    assert!(!audio.samples.into_vec().is_empty());
}

#[traced_test]
#[test]
fn speak_batch_synthesizes_each_sentence_independently() {
    let model = load_synthetic_model("dengjen_piper_synthetic_speak_batch_test");
    let audios = model
        .speak_batch(vec!["t".to_string(), "s".to_string()])
        .expect("batch synthesis against synthetic fixture failed");
    assert_eq!(audios.len(), 2);
    assert!(logs_contain("speak_batch"));
}

#[traced_test]
#[test]
fn phonemize_text_passes_through_unchanged_for_the_text_phoneme_type() {
    let model = load_synthetic_model("dengjen_piper_synthetic_phonemize_text_test");
    let phonemes = model.phonemize_text("ts").unwrap();
    assert_eq!(phonemes.num_sentences(), 1);
    assert_eq!(phonemes.sentences()[0], "ts");
    assert!(logs_contain("phonemize_text"));
}

#[test]
fn audio_output_info_reflects_the_configured_sample_rate() {
    let model = load_synthetic_model("dengjen_piper_synthetic_audio_output_info_test");
    let info = model.audio_output_info().unwrap();
    assert_eq!(info.sample_rate, 22050);
}

#[test]
fn a_single_speaker_voice_reports_no_default_speaker() {
    let model = load_synthetic_model("dengjen_piper_synthetic_default_synth_config_test");
    let default = model
        .get_default_synthesis_config()
        .unwrap()
        .expect("Piper models always report a default synthesis config");
    assert_eq!(default.speaker, None);
}

#[test]
fn a_voice_with_an_empty_speaker_map_accepts_its_own_default_config_and_speaks() {
    let model = load_synthetic_model_with_speaker_map(
        "dengjen_piper_synthetic_empty_speaker_map_test",
        "{}",
    );
    let default = model.get_default_synthesis_config().unwrap().unwrap();
    model
        .set_fallback_synthesis_config(&default)
        .expect("a single-speaker voice must accept its own default config");
    assert!(model.speak_one_sentence("t".to_string()).is_ok());
}

#[test]
fn fallback_synthesis_config_starts_at_the_factory_default_then_updates_on_set() {
    let model = load_synthetic_model("dengjen_piper_synthetic_fallback_config_roundtrip_test");
    let initial = model.get_fallback_synthesis_config().unwrap().unwrap();
    assert_eq!(initial.speaker, None);

    let mut parameters = HashMap::new();
    parameters.insert("noise_scale".to_string(), 1.5f32);
    parameters.insert("length_scale".to_string(), 1.0f32);
    parameters.insert("noise_w".to_string(), 0.8f32);
    model
        .set_fallback_synthesis_config(&dengjen_tts_core::SynthesisConfig {
            speaker: Some(0),
            parameters,
        })
        .expect("failed to set fallback synthesis config");

    let updated = model.get_fallback_synthesis_config().unwrap().unwrap();
    assert_eq!(updated.parameters.get("noise_scale"), Some(&1.5));
}

#[test]
fn set_fallback_synthesis_config_rejects_an_unknown_speaker_id() {
    let model = load_synthetic_model("dengjen_piper_synthetic_unknown_speaker_test");
    let result = model.set_fallback_synthesis_config(&dengjen_tts_core::SynthesisConfig {
        speaker: Some(99),
        parameters: HashMap::new(),
    });
    assert!(result.is_err());
}

#[test]
fn get_speakers_and_speaker_name_to_id_reflect_the_configured_speaker_map() {
    let model = load_synthetic_model("dengjen_piper_synthetic_get_speakers_test");
    let speakers = model.get_speakers().unwrap().unwrap();
    assert_eq!(speakers.get(&0), Some(&"default".to_string()));
    assert_eq!(model.speaker_name_to_id("default").unwrap(), Some(0));
    assert_eq!(model.speaker_name_to_id("nobody").unwrap(), None);
}

#[test]
fn get_language_reads_the_configured_language_code() {
    let model = load_synthetic_model("dengjen_piper_synthetic_get_language_test");
    assert_eq!(model.get_language().unwrap(), Some("en-US".to_string()));
}

#[test]
fn properties_reports_an_unknown_quality_when_the_config_omits_it() {
    let model = load_synthetic_model("dengjen_piper_synthetic_properties_test");
    let properties = model.properties().unwrap();
    assert_eq!(properties.get("quality"), Some(&"unknown".to_string()));
}

#[traced_test]
#[test]
fn from_config_path_logs_the_load_error_via_tracing() {
    let dir = std::env::temp_dir().join("dengjen_piper_missing_model_path_test");
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("does_not_exist.json");

    let result = dengjen_tts_piper::from_config_path(&config_path);
    std::fs::remove_dir_all(&dir).ok();

    assert!(result.is_err(), "loading a missing config file should fail");
    assert!(logs_contain("from_config_path"));
}

#[test]
fn piper_plus_eight_input_openjtalk_model_synthesizes_end_to_end() {
    let dir = std::env::temp_dir().join(format!(
        "dengjen_piper_plus_eight_input_openjtalk_test_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synthetic_piper_plus.onnx"),
        dir.join("model.onnx"),
    )
    .unwrap();
    let config_path = dir.join("model.onnx.json");
    let config_json = r#"{
        "dataset": "tsukuyomi_zs",
        "language": {"code": "ja_JP"},
        "audio": {"sample_rate": 22050, "quality": "medium"},
        "num_speakers": 1,
        "speaker_id_map": {"tsukuyomi": 0},
        "language_id_map": {"ja": 0, "en": 1},
        "piper_plus": {"language_id": 0, "language_family": "ja"},
        "inference": {"noise_scale": 0.4, "length_scale": 1.0, "noise_w": 0.5},
        "phoneme_type": "openjtalk",
        "phoneme_id_map": {
            "_": [0], "^": [1], "$": [2], "?": [3], "[": [8], "]": [9],
            "k": [32], "o": [14], "N": [25], "n": [45], "i": [11], "h": [42], "a": [10]
        }
    }"#;
    std::fs::write(&config_path, config_json).unwrap();

    let model = dengjen_tts_piper::from_config_path(&config_path)
        .expect("failed to load synthetic Piper-Plus 8-input model");
    std::fs::remove_dir_all(&dir).ok();

    assert_eq!(model.get_language().unwrap(), Some("ja_JP".to_string()));
    let audio = model
        .speak_one_sentence("^k[o\u{E01A}niha$".to_string())
        .expect("8-input Piper-Plus synthesis should succeed");
    assert_eq!(audio.info.sample_rate, 22050);
    assert!(!audio.samples.into_vec().is_empty());

    let batch = model
        .speak_batch(vec![
            "^ko$\t0,0,0;-1,1,2;0,2,2;0,0,0".to_string(),
            "^ko$\t0,0,0;0,1,2;1,2,2;0,0,0".to_string(),
            "^ha?".to_string(),
        ])
        .expect("8-input Piper-Plus batch synthesis with inline prosody should succeed");
    let samples: Vec<Vec<f32>> = batch
        .into_iter()
        .map(|audio| audio.samples.into_vec())
        .collect();
    // The fixture graph outputs `sum(prosody_features) / 8`.
    assert_eq!(samples, [vec![0.75; 4], vec![1.0; 4], vec![0.0; 4]]);

    for bad_prosody in ["^ko$\t0,0,0", "^ko$\tbad"] {
        assert!(
            matches!(
                model.speak_one_sentence(bad_prosody.to_string()),
                Err(dengjen_tts_core::DengjenError::PhonemizationError(_))
            ),
            "expected PhonemizationError for `{bad_prosody}`"
        );
    }

    if std::env::var_os("DENGJEN_JA_DICT_DIR").is_none() {
        let err = model
            .phonemize_text("こんにちは。")
            .err()
            .expect("openjtalk phonemize without DENGJEN_JA_DICT_DIR or feature should error")
            .to_string();
        #[cfg(feature = "japanese")]
        assert!(err.contains("DENGJEN_JA_DICT_DIR"), "got: {err}");
        #[cfg(not(feature = "japanese"))]
        assert!(err.contains("japanese"), "got: {err}");
    }
}

fn upstream_multilingual_173_map_json() -> serde_json::Value {
    let syms = [
        "_", "^", "$", "?", "\u{E016}", "\u{E017}", "\u{E018}", "#", "[", "]", "a", "i", "u", "e",
        "o", "A", "I", "U", "E", "O", "\u{E000}", "\u{E001}", "\u{E002}", "\u{E003}", "\u{E004}",
        "N", "\u{E019}", "\u{E01A}", "\u{E01B}", "\u{E01C}", "\u{E005}", "q", "k", "\u{E006}",
        "\u{E007}", "g", "\u{E008}", "\u{E009}", "t", "\u{E00A}", "d", "\u{E00B}", "p", "\u{E00C}",
        "b", "\u{E00D}", "\u{E00E}", "\u{E00F}", "s", "\u{E010}", "z", "j", "\u{E011}", "f", "h",
        "\u{E012}", "v", "n", "\u{E013}", "m", "\u{E014}", "r", "\u{E015}", "w", "y", "\u{0251}",
        "\u{00E6}", "\u{028C}", "\u{0259}", "\u{0254}", "\u{025B}", "\u{025A}", "\u{025C}",
        "\u{026A}", "\u{028A}", "\u{02D0}", "\u{E053}", "l", "\u{0261}", "\u{014B}", "\u{0279}",
        "\u{0283}", "\u{0292}", "\u{03B8}", "\u{00F0}", "\u{E054}", "\u{E055}", "\u{02C8}",
        "\u{02CC}", " ", ",", ".", ";", ":", "!", "-", "'", "\u{E020}", "\u{E021}", "\u{E022}",
        "\u{E023}", "\u{E024}", "\u{0255}", "\u{E025}", "\u{E026}", "\u{0282}", "\u{027B}",
        "\u{E027}", "x", "\u{0264}", "\u{E01E}", "\u{E028}", "\u{E029}", "\u{E02A}", "\u{E02B}",
        "\u{E02C}", "\u{E02D}", "\u{E02E}", "\u{E02F}", "\u{E030}", "\u{E031}", "\u{E032}",
        "\u{E033}", "\u{E034}", "\u{E035}", "\u{E036}", "\u{E037}", "\u{E038}", "\u{E039}",
        "\u{E03A}", "\u{E03B}", "\u{E03C}", "\u{E03D}", "\u{E03E}", "\u{E03F}", "\u{E040}",
        "\u{E041}", "\u{E042}", "\u{E043}", "\u{E044}", "\u{E045}", "\u{0268}", "\u{E046}",
        "\u{E047}", "\u{E048}", "\u{E049}", "\u{E04A}", "\u{0272}", "\u{027E}", "\u{E01D}",
        "\u{03B2}", "\u{0263}", "\u{029D}", "\u{00A1}", "\u{00BF}", "\u{E056}", "\u{E057}",
        "\u{E058}", "\u{00F8}", "\u{0153}", "\u{0265}", "\u{0281}", "\u{2014}", "\u{2013}",
        "\u{2026}", "\u{00AB}", "\u{00BB}", "\u{00E3}", "\u{1EBD}", "\u{0129}", "\u{00F5}",
        "\u{0169}", "\u{028E}",
    ];
    let map: serde_json::Map<String, serde_json::Value> = syms
        .into_iter()
        .enumerate()
        .map(|(idx, s)| (s.to_string(), serde_json::json!([idx as i64])))
        .collect();
    serde_json::Value::Object(map)
}

#[test]
fn piper_plus_multilingual_model_synthesizes_one_shot_and_streaming_with_prosody() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let one_shot_dir = std::env::temp_dir().join(format!(
        "dengjen_piper_plus_multilingual_oneshot_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&one_shot_dir).unwrap();
    std::fs::copy(
        fixtures.join("synthetic_piper_plus.onnx"),
        one_shot_dir.join("model.onnx"),
    )
    .unwrap();
    let config_json = serde_json::json!({
        "language": {"code": "ja-en-zh-es-fr-pt"},
        "audio": {"sample_rate": 22050, "quality": "medium"},
        "num_speakers": 1,
        "speaker_id_map": {"default": 0},
        "language_id_map": {"ja": 0, "en": 1, "zh": 2, "es": 3, "fr": 4, "pt": 5},
        "piper_plus": {"language_id": 1, "language_family": "en"},
        "inference": {"noise_scale": 0.4, "length_scale": 1.0, "noise_w": 0.5},
        "phoneme_type": "multilingual",
        "phoneme_id_map": upstream_multilingual_173_map_json()
    });
    let one_shot_cfg = one_shot_dir.join("model.onnx.json");
    std::fs::write(&one_shot_cfg, config_json.to_string()).unwrap();
    let model = dengjen_tts_piper::from_config_path(&one_shot_cfg)
        .expect("failed to load synthetic multilingual one-shot model");
    std::fs::remove_dir_all(&one_shot_dir).ok();

    let tagged = "^_b_\u{02C8}_\u{0254}_\u{026A}_$\t0,0,0;0,0,0;0,0,4;0,0,0;0,2,4;0,0,0;0,2,4;0,0,0;0,0,4;0,0,0;0,0,0".to_string();
    let samples = model
        .speak_one_sentence(tagged.clone())
        .expect("multilingual one-shot synthesis should succeed")
        .samples
        .into_vec();
    // Sum of prosody triples is 4 + 2 + 4 + 2 + 4 + 4 = 20 -> 20 / 8 = 2.5.
    assert_eq!(samples, vec![2.5; 4]);

    let stream_dir = std::env::temp_dir().join(format!(
        "dengjen_piper_plus_multilingual_streaming_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&stream_dir).unwrap();
    std::fs::copy(
        fixtures.join("synthetic_piper_prosody_encoder.onnx"),
        stream_dir.join("encoder.onnx"),
    )
    .unwrap();
    std::fs::copy(
        fixtures.join("synthetic_piper_upsampling_decoder.onnx"),
        stream_dir.join("decoder.onnx"),
    )
    .unwrap();
    let mut stream_cfg_val = config_json.clone();
    stream_cfg_val["streaming"] = serde_json::json!(true);
    let stream_cfg = stream_dir.join("model.onnx.json");
    std::fs::write(&stream_cfg, stream_cfg_val.to_string()).unwrap();
    let stream_model = dengjen_tts_piper::from_config_path(&stream_cfg)
        .expect("failed to load synthetic multilingual streaming model");
    std::fs::remove_dir_all(&stream_dir).ok();

    let one_shot_from_stream = stream_model
        .speak_one_sentence(tagged.clone())
        .unwrap()
        .samples
        .into_vec();
    let streamed: Vec<f32> = stream_model
        .stream_synthesis(tagged, 20, 3, dengjen_tts_core::CancellationToken::new())
        .unwrap()
        .flat_map(|chunk| chunk.unwrap().into_vec())
        .collect();
    assert_eq!(one_shot_from_stream, streamed);

    #[cfg(feature = "espeak")]
    {
        let sentences = model
            .phonemize_text("Button. Kitten, certain, mountain, and cotton.")
            .expect("espeak multilingual phonemization should succeed on 173-symbol inventory")
            .to_vec();
        assert_eq!(sentences.len(), 2);
        let batch = model
            .speak_batch(sentences)
            .expect("synthesizing phonemized multilingual English sentences should succeed");
        assert_eq!(batch.len(), 2);

        let plan_b = model
            .phonemize_text("Pick Plan B. Then we leave.")
            .expect("Pick Plan B. Then we leave. should phonemize")
            .to_vec();
        assert_eq!(plan_b.len(), 2, "expected 2 sentences, got {plan_b:?}");

        let tolkien = model
            .phonemize_text("Meet J. R. R. Tolkien!")
            .expect("J. R. R. Tolkien should phonemize")
            .to_vec();
        assert_eq!(tolkien.len(), 1, "expected 1 sentence, got {tolkien:?}");
    }

    #[cfg(not(feature = "espeak"))]
    {
        let err = model
            .phonemize_text("Hello world!")
            .err()
            .expect("Latin segment without espeak feature must error")
            .to_string();
        assert!(err.contains("espeak"), "got: {err}");
    }

    #[cfg(feature = "japanese")]
    if std::env::var_os("DENGJEN_JA_DICT_DIR").is_some() {
        let ja_sentences = model
            .phonemize_text("「お元気ですか？！」")
            .expect("Japanese multilingual phonemization with DENGJEN_JA_DICT_DIR should succeed")
            .to_vec();
        assert_eq!(ja_sentences.len(), 1);
        let (clean, _) = ja_sentences[0]
            .split_once('\t')
            .expect("prosody trailer must be attached");
        assert!(clean.starts_with("^_"));
        assert!(clean.ends_with("_\u{E016}"));
        assert!(model.speak_batch(ja_sentences).is_ok());
    }
}
