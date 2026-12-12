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
    // The fixture graph outputs `[sum(prosody_features) / 8, lid, sum(input) / 64, input_lengths]`.
    assert_eq!(
        samples,
        [
            vec![0.75, 0.0, 49.0 / 64.0, 4.0],
            vec![1.0, 0.0, 49.0 / 64.0, 4.0],
            vec![0.0, 0.0, 56.0 / 64.0, 4.0],
        ]
    );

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

fn load_synthetic_multilingual_model(
    tag: &str,
    lang_code: &str,
    lang_family: &str,
    language_id: i64,
) -> Arc<dyn dengjen_tts_core::DengjenModel + Send + Sync> {
    let dir = std::env::temp_dir().join(format!(
        "dengjen_piper_plus_multilingual_{tag}_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synthetic_piper_plus.onnx"),
        dir.join("model.onnx"),
    )
    .unwrap();
    let config_path = dir.join("model.onnx.json");
    let config_json = format!(
        r##"{{
            "dataset": "tsukuyomi_chan",
            "language": {{"code": "{lang_code}", "family": "{lang_family}"}},
            "audio": {{"sample_rate": 22050, "quality": "medium"}},
            "num_speakers": 1,
            "speaker_id_map": {{"tsukuyomi": 0}},
            "language_id_map": {{"ja": 0, "en": 1, "zh": 2, "es": 3, "fr": 4, "pt": 5}},
            "piper_plus": {{"language_id": {language_id}, "language_family": "{lang_family}"}},
            "inference": {{"noise_scale": 0.4, "length_scale": 1.0, "noise_w": 0.5}},
            "phoneme_type": "multilingual",
            "phoneme_id_map": {{
                "_": [0], "^": [1], "$": [2], "?": [3], "#": [7], "[": [8], "]": [9],
                "a": [10], "i": [11], "u": [12], "e": [13], "o": [14],
                "A": [15], "I": [16], "U": [17], "E": [18], "O": [19],
                "\uE000": [20], "\uE001": [21], "\uE002": [22], "\uE003": [23], "\uE004": [24],
                "N": [25], "\uE019": [26], "\uE01A": [27], "\uE01B": [28], "\uE01C": [29],
                "\uE005": [30], "q": [31], "k": [32], "\uE006": [33], "\uE008": [34],
                "g": [35], "\uE00E": [36], "\uE00F": [37], "t": [38], "\uE00A": [39],
                "d": [40], "p": [42], "b": [44], "s": [48], "\uE010": [49], "z": [50],
                "j": [51], "\uE011": [52], "f": [53], "h": [54], "\uE012": [55], "v": [56],
                "n": [57], "\uE013": [58], "m": [59], "\uE014": [60], "r": [61], "\uE015": [62],
                "w": [63], "y": [64], "ɪ": [65], "ʊ": [66], "ɛ": [67], "ɔ": [68], "æ": [69],
                "ɑ": [70], "ʌ": [71], "ə": [72], "ɜ": [73], "ɹ": [74], "ð": [77], "θ": [78],
                "ŋ": [79], "ʃ": [80], "ʒ": [81], "\uE055": [82], "\uE054": [83], "l": [84],
                "ɡ": [85], "x": [86], "ˈ": [87], "ˌ": [88], "ː": [89],
                "\uE028": [90], "\uE02A": [91], "\uE029": [92], "\uE02B": [93],
                "ɔɪ": [94], "\uE046": [95], "\uE047": [96], "\uE048": [97],
                "\uE01E": [119], "ɚ": [127], "\uE01D": [140], "ɲ": [141], "ʎ": [142],
                "β": [143], "ɣ": [144], "ʁ": [145], "\uE057": [146], "\uE058": [147],
                "\uE056": [148], "œ\u0303": [149], "ø": [150], "œ": [151], "ɐ": [152],
                "ɐ\u0303": [153], "ẽ": [154], "ĩ": [155], "õ": [156], "ũ": [157], "ɾ": [167],
                "\uE016": [4], "\uE017": [5], "\uE018": [6]
            }}
        }}"##
    );
    std::fs::write(&config_path, config_json).unwrap();

    let model = dengjen_tts_piper::from_config_path(&config_path)
        .expect("failed to load synthetic multilingual Piper-Plus model");
    std::fs::remove_dir_all(&dir).ok();
    model
}

#[test]
fn piper_plus_multilingual_voices_pass_distinct_language_ids_and_aligned_prosody() {
    let cases = [
        ("ja", "ja_JP", "ja", 0_i64),
        ("en", "en_US", "en", 1_i64),
        ("zh", "zh_CN", "zh", 2_i64),
        ("es", "es_ES", "es", 3_i64),
        ("fr", "fr_FR", "fr", 4_i64),
        ("pt", "pt_BR", "pt", 5_i64),
    ];

    for (tag, code, family, lid) in cases {
        let model = load_synthetic_multilingual_model(tag, code, family, lid);
        assert_eq!(model.get_language().unwrap(), Some(code.to_string()));

        // Unframed raw IPA `"bˈɔɪ"` maps `"ɔɪ"` -> 94 and wraps with `[BOS=1, PAD=0, 44, 0, 87, 0, 94, 0, EOS=2]`.
        let untagged = model
            .speak_one_sentence("bˈɔɪ".to_string())
            .expect("multilingual untagged synthesis should succeed")
            .samples
            .into_vec();
        let expected_sum = (1 + 44 + 87 + 94 + 2) as f32 / 64.0;
        assert_eq!(untagged, vec![0.0, lid as f32, expected_sum, 9.0]);

        // Pre-framed sentence with PUA v2 `\u{E062}` resolves to `"ɔɪ"` (94) and carries inline prosody rows.
        let tagged = "^_b_ˈ_\u{E062}_$\t0,0,0;0,0,0;0,0,3;0,0,0;0,2,3;0,0,0;0,2,3;0,0,0;0,0,0";
        let with_prosody = model
            .speak_one_sentence(tagged.to_string())
            .expect("multilingual inline-prosody synthesis should succeed")
            .samples
            .into_vec();
        // Prosody sum = (0+0+3) + (0+2+3) + (0+2+3) = 13 -> 13 / 8 = 1.625.
        assert_eq!(with_prosody, vec![1.625, lid as f32, expected_sum, 9.0]);
    }

    #[cfg(feature = "japanese")]
    if std::env::var_os("DENGJEN_JA_DICT_DIR").is_some() {
        let ja_model = load_synthetic_multilingual_model("ja_real_dict", "ja_JP", "ja", 0);
        let ja_phonemes = ja_model
            .phonemize_text("こんにちは！東京ですか？")
            .expect("Japanese multilingual phonemization with DENGJEN_JA_DICT_DIR should succeed");
        assert_eq!(ja_phonemes.num_sentences(), 2);
        let ja_audios = ja_model
            .speak_batch(ja_phonemes.sentences().clone())
            .expect("Japanese multilingual batch synthesis should succeed");
        assert_eq!(ja_audios.len(), 2);
        for audio in ja_audios {
            let out = audio.samples.into_vec();
            assert_eq!(out[1], 0.0, "expected lid=0 for ja");
            assert!(out[3] > 5.0, "expected inter-padded token sequence");
        }
    }

    #[cfg(feature = "espeak")]
    {
        let en_model = load_synthetic_multilingual_model("en_espeak", "en_US", "en", 1);
        match en_model.phonemize_text(
            "Hello boy! Ask Dr. Smith about the button, kitten, certain, mountain, and cotton.",
        ) {
            Ok(phonemes) => {
                assert_eq!(phonemes.num_sentences(), 2);
                let audios = en_model
                    .speak_batch(phonemes.sentences().clone())
                    .expect("espeak-backed English multilingual synthesis should succeed");
                assert_eq!(audios.len(), 2);
                for audio in audios {
                    let out = audio.samples.into_vec();
                    assert_eq!(out[1], 1.0, "expected lid=1 for en");
                    assert!(out[0] > 0.0, "expected non-zero stress/word-length prosody");
                    assert!(out[3] >= 7.0, "expected BOS/PAD-framed sequence");
                }
            }
            Err(dengjen_tts_core::DengjenError::PhonemizationError(msg))
                if dengjen_espeak_phonemizer::test_may_skip_without_data(&msg) => {}
            Err(other) => panic!("unexpected English multilingual phonemization failure: {other}"),
        }
    }
}

#[test]
fn streamed_multilingual_audio_matches_one_shot_audio_with_inline_prosody() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dir = std::env::temp_dir().join(format!(
        "dengjen_piper_multilingual_streaming_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (fixture, name) in [
        ("synthetic_piper_prosody_encoder.onnx", "encoder.onnx"),
        ("synthetic_piper_upsampling_decoder.onnx", "decoder.onnx"),
    ] {
        std::fs::copy(fixtures.join(fixture), dir.join(name)).unwrap();
    }
    let config_path = dir.join("model.onnx.json");
    let config_json = r#"{
        "language": {"code": "es_ES"},
        "audio": {"sample_rate": 22050, "quality": "medium"},
        "num_speakers": 1,
        "speaker_id_map": {},
        "language_id_map": {"ja": 0, "es": 3},
        "piper_plus": {"language_id": 3, "language_family": "es"},
        "streaming": true,
        "inference": {"noise_scale": 0.4, "length_scale": 1.0, "noise_w": 0.5},
        "phoneme_type": "multilingual",
        "phoneme_id_map": {"_": [0], "^": [1], "$": [2], "o": [14], "l": [84], "a": [10]}
    }"#;
    std::fs::write(&config_path, config_json).unwrap();

    let model = dengjen_tts_piper::from_config_path(&config_path)
        .expect("failed to load synthetic multilingual streaming Piper model");
    std::fs::remove_dir_all(&dir).ok();

    let phonemes = "^_o_l_a_$\t0,0,0;0,0,0;0,2,3;0,0,0;0,0,3;0,0,0;0,0,3;0,0,0;0,0,0".to_string();
    let one_shot = model
        .speak_one_sentence(phonemes.clone())
        .expect("one-shot multilingual streaming synthesis should succeed")
        .samples
        .into_vec();
    let chunks: Vec<Vec<f32>> = model
        .stream_synthesis(phonemes, 20, 3, dengjen_tts_core::CancellationToken::new())
        .expect("multilingual stream_synthesis should start")
        .map(|chunk| chunk.expect("chunk should decode").into_vec())
        .collect();

    // Prosody sum = (0+2+3) + (0+0+3) + (0+0+3) = 11.
    let expected: Vec<f32> = (0..200)
        .flat_map(|frame| std::iter::repeat_n((frame + 11) as f32, 256))
        .collect();
    assert!(chunks.len() > 1);
    assert_eq!(one_shot, expected);
    assert_eq!(chunks.concat(), expected);
}
