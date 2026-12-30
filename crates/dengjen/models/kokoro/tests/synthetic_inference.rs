#[cfg(feature = "japanese")]
use dengjen_tts_core::DengjenError;
use dengjen_tts_core::{DengjenModel, DengjenResult, SynthesisConfig, UnknownSymbol};
use dengjen_tts_kokoro::{KokoroModel, KokoroVoiceConfig};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use tracing_test::traced_test;

const STYLE_DIM: usize = 256;
const MAX_TOKEN_LEN: usize = 510;

fn write_scaled_synthetic_voice_file(dir: &std::path::Path, voice_name: &str, scale: f32) {
    let path = dir.join(format!("{voice_name}.bin"));
    let mut bytes = Vec::with_capacity(MAX_TOKEN_LEN * STYLE_DIM * 4);
    for row in 0..MAX_TOKEN_LEN {
        for _ in 0..STYLE_DIM {
            bytes.extend_from_slice(&(row as f32 * scale).to_le_bytes());
        }
    }
    std::fs::write(&path, &bytes).unwrap();
}

fn write_minimal_vocab(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("tokenizer.json");
    let mut f = std::fs::File::create(&path).unwrap();
    f.write_all(r#"{"model": {"vocab": {"$": 0, "t": 1, "ɛ": 2, "s": 3}}}"#.as_bytes())
        .unwrap();
    path
}

fn build_model_with_voices(test_name: &str, voices: &[&str]) -> (KokoroModel, PathBuf) {
    let scaled_voices: Vec<(&str, f32)> = voices.iter().map(|&v| (v, 1.0)).collect();
    build_model_with_scaled_voices(test_name, &scaled_voices)
}

fn build_model_with_scaled_voices(
    test_name: &str,
    voices: &[(&str, f32)],
) -> (KokoroModel, PathBuf) {
    try_build_model_with_scaled_voices(test_name, voices)
        .expect("failed to load synthetic Kokoro model")
}

fn try_build_model_with_scaled_voices(
    test_name: &str,
    voices: &[(&str, f32)],
) -> DengjenResult<(KokoroModel, PathBuf)> {
    let dir = std::env::temp_dir().join(format!("dengjen_kokoro_synthetic_inference_{test_name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let voices_dir = dir.join("voices");
    std::fs::create_dir_all(&voices_dir).unwrap();
    for (voice, scale) in voices {
        write_scaled_synthetic_voice_file(&voices_dir, voice, *scale);
    }
    let vocab_path = write_minimal_vocab(&dir);

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let model_path = manifest_dir.join("tests/fixtures/synthetic_kokoro.onnx");

    let config = KokoroVoiceConfig {
        model_path,
        voices_dir,
        vocab_path,
        sample_rate: 24000,
        voices: voices.iter().map(|(v, _)| v.to_string()).collect(),
    };
    KokoroModel::from_config(config).map(|model| (model, dir))
}

#[cfg(feature = "japanese")]
fn try_build_model_with_voices(
    test_name: &str,
    voices: &[&str],
) -> DengjenResult<(KokoroModel, PathBuf)> {
    let scaled_voices: Vec<(&str, f32)> = voices.iter().map(|&v| (v, 1.0)).collect();
    try_build_model_with_scaled_voices(test_name, &scaled_voices)
}

#[test]
fn unknown_phoneme_checks_against_the_voice() {
    let (model, dir) = build_model_with_voices("unknown_phoneme", &["test_voice"]);

    assert_eq!(model.unknown_phoneme("t\u{025b} st").unwrap(), None);
    assert_eq!(
        model.unknown_phoneme("tʘ").unwrap(),
        Some(UnknownSymbol::Phoneme('ʘ'))
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn unknown_phoneme_reports_the_boundary_symbol() {
    let (model, dir) = build_model_with_voices("boundary_symbol", &["test_voice"]);

    assert_eq!(
        model.unknown_phoneme("t$s").unwrap(),
        Some(UnknownSymbol::Phoneme('$'))
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn sound_set_leaves_out_the_boundary_symbol() {
    let (model, dir) = build_model_with_voices("sound_set", &["test_voice"]);

    let sound_set = model.sound_set().unwrap();

    assert_eq!(sound_set, ["s", "t", "\u{025b}"]);
    for symbol in &sound_set {
        assert_eq!(model.unknown_phoneme(symbol).unwrap(), None, "{symbol:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[traced_test]
#[test]
fn synthesizes_against_synthetic_fixture_without_panicking() {
    let (model, dir) = build_model_with_voices("basic", &["test_voice"]);

    let audio = model
        .speak_one_sentence("t\u{025b}st".to_string())
        .expect("synthesis against synthetic fixture failed");

    assert_eq!(audio.info.sample_rate, 24000);
    let samples = audio.samples.into_vec();
    assert!(!samples.is_empty(), "expected non-empty output samples");

    assert_eq!(samples.len(), 16000);
    assert!(logs_contain("speak_one_sentence"));

    std::fs::remove_dir_all(&dir).ok();
}

#[traced_test]
#[test]
fn speak_batch_synthesizes_each_sentence_independently() {
    let (model, dir) = build_model_with_voices("speak_batch", &["test_voice"]);

    let audios = model
        .speak_batch(vec!["t\u{025b}st".to_string(), "t\u{025b}st".to_string()])
        .expect("batch synthesis against synthetic fixture failed");

    assert_eq!(audios.len(), 2);
    assert!(logs_contain("speak_batch"));

    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(feature = "espeak")]
#[traced_test]
#[test]
fn phonemize_text_emits_its_instrumentation_span() {
    let _guard = lock_espeak();
    let (model, dir) = build_model_with_voices("phonemize_text_span", &["af_test"]);

    match model.phonemize_text("hi") {
        Ok(_) => {}
        Err(dengjen_tts_core::DengjenError::PhonemizationError(msg))
            if dengjen_phonemizer::espeak::test_may_skip_without_data(&msg) =>
        {
            eprintln!(
                "skipping phonemize_text_emits_its_instrumentation_span: espeak-ng data unavailable on this machine"
            );
            std::fs::remove_dir_all(&dir).ok();
            return;
        }
        Err(e) => panic!("phonemization against the espeak backend failed: {e}"),
    }
    assert!(logs_contain("phonemize_text"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn get_speakers_returns_configured_voices_indexed_by_position() {
    let (model, dir) = build_model_with_voices("get_speakers", &["voice_a", "voice_b"]);

    let speakers = model
        .get_speakers()
        .expect("get_speakers should not error")
        .expect("expected Some speaker map for a multi-voice config");

    assert_eq!(
        speakers,
        &HashMap::from([(0, "voice_a".to_string()), (1, "voice_b".to_string())])
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn get_default_synthesis_config_selects_speaker_zero() {
    let (model, dir) = build_model_with_voices("default_config", &["voice_a", "voice_b"]);

    let config = model
        .get_default_synthesis_config()
        .expect("get_default_synthesis_config should not error")
        .expect("expected Some default synthesis config");

    assert_eq!(config.speaker, Some(0));
    assert!(config.parameters.is_empty());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn get_fallback_synthesis_config_reflects_a_previously_set_speaker() {
    let (model, dir) = build_model_with_voices("fallback_roundtrip", &["voice_a", "voice_b"]);

    model
        .set_fallback_synthesis_config(&SynthesisConfig {
            speaker: Some(1),
            parameters: HashMap::new(),
        })
        .expect("set_fallback_synthesis_config should not error");

    let config = model
        .get_fallback_synthesis_config()
        .expect("get_fallback_synthesis_config should not error")
        .expect("expected Some fallback synthesis config after it was set");

    assert_eq!(config.speaker, Some(1));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn set_fallback_synthesis_config_rejects_an_unknown_speaker_id() {
    let (model, dir) = build_model_with_voices("unknown_speaker", &["voice_a", "voice_b"]);

    let result = model.set_fallback_synthesis_config(&SynthesisConfig {
        speaker: Some(99),
        parameters: HashMap::new(),
    });

    assert!(
        matches!(
            result,
            Err(dengjen_tts_core::DengjenError::InvalidConfiguration(_))
        ),
        "expected an unknown speaker id to be rejected, got: {result:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn synthesis_falls_back_to_the_default_voice_for_an_unset_speaker() {
    let (model, dir) = build_model_with_voices("unset_speaker", &["voice_a", "voice_b"]);

    let audio = model
        .speak_one_sentence("t\u{025b}st".to_string())
        .expect("synthesis with no speaker selected should use the default voice");
    assert!(!audio.samples.into_vec().is_empty());

    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(feature = "espeak")]
static ESPEAK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(feature = "espeak")]
fn lock_espeak() -> std::sync::MutexGuard<'static, ()> {
    ESPEAK_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(feature = "espeak")]
#[test]
fn phonemize_text_rejects_a_preset_without_a_language_prefix() {
    let _guard = lock_espeak();
    let (model, dir) = build_model_with_voices("phonemize_unprefixed", &["test_voice"]);

    let error = model.phonemize_text("hi").err();

    assert!(
        matches!(&error, Some(dengjen_tts_core::DengjenError::PhonemizationError(msg)) if msg.contains("test_voice")),
        "{error:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(all(feature = "espeak", not(feature = "japanese")))]
#[test]
fn phonemize_text_follows_the_selected_presets_language() {
    let _guard = lock_espeak();
    let (model, dir) = build_model_with_voices("phonemize_language", &["af_test", "jf_test"]);
    let english = match model.phonemize_text("こんにちは") {
        Ok(phonemes) => phonemes.to_vec(),
        Err(dengjen_tts_core::DengjenError::PhonemizationError(msg))
            if dengjen_phonemizer::espeak::test_may_skip_without_data(&msg) =>
        {
            std::fs::remove_dir_all(&dir).ok();
            return;
        }
        Err(e) => panic!("phonemization failed: {e}"),
    };
    model
        .set_fallback_synthesis_config(&SynthesisConfig {
            speaker: Some(1),
            parameters: HashMap::new(),
        })
        .unwrap();

    let japanese = model.phonemize_text("こんにちは").unwrap().to_vec();

    assert_ne!(english, japanese);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn switching_the_selected_speaker_changes_the_synthesized_audio() {
    // The synthetic fixture's output is a direct function of the style tensor,
    // so distinguishably-scaled voice files let a real output difference prove
    // synthesis used the *selected* voice, not always the first configured one.
    let (model, dir) =
        build_model_with_scaled_voices("speaker_switch", &[("voice_a", 1.0), ("voice_b", 5.0)]);

    let audio_a = model
        .speak_one_sentence("t\u{025b}st".to_string())
        .expect("synthesis with default (index 0) speaker failed");

    model
        .set_fallback_synthesis_config(&SynthesisConfig {
            speaker: Some(1),
            parameters: HashMap::new(),
        })
        .unwrap();
    let audio_b = model
        .speak_one_sentence("t\u{025b}st".to_string())
        .expect("synthesis with speaker 1 selected failed");

    assert_ne!(
        audio_a.samples.into_vec(),
        audio_b.samples.into_vec(),
        "expected switching the selected speaker to change the synthesized audio"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[traced_test]
#[test]
fn from_config_path_logs_the_load_error_via_tracing() {
    let dir = std::env::temp_dir().join("dengjen_kokoro_missing_model_path_test");
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("does_not_exist.json");

    let result = dengjen_tts_kokoro::from_config_path(&config_path);
    std::fs::remove_dir_all(&dir).ok();

    assert!(result.is_err(), "loading a missing config file should fail");
    assert!(logs_contain("from_config_path"));
}

#[cfg(feature = "japanese")]
static JA_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(feature = "japanese")]
struct DictionaryVarGuard {
    previous: Option<std::ffi::OsString>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(feature = "japanese")]
impl Drop for DictionaryVarGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var("DENGJEN_JA_DICT_DIR", value),
            None => std::env::remove_var("DENGJEN_JA_DICT_DIR"),
        }
    }
}

#[cfg(feature = "japanese")]
fn hold_dictionary_var(unset: bool) -> DictionaryVarGuard {
    let lock = JA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let previous = std::env::var_os("DENGJEN_JA_DICT_DIR");
    if unset {
        std::env::remove_var("DENGJEN_JA_DICT_DIR");
    }
    DictionaryVarGuard {
        previous,
        _lock: lock,
    }
}

#[cfg(feature = "japanese")]
#[test]
fn a_japanese_voice_without_the_dictionary_variable_still_loads() {
    let _guard = hold_dictionary_var(true);
    assert!(try_build_model_with_voices("ja_no_dict", &["af_test", "jf_test"]).is_ok());
}

#[cfg(feature = "japanese")]
#[test]
fn a_japanese_preset_without_the_dictionary_variable_errors_when_used_naming_it() {
    let _guard = hold_dictionary_var(true);
    let (model, dir) = build_model_with_voices("ja_no_dict_use", &["jf_test"]);
    let result = model.phonemize_text("こんにちは。");
    std::fs::remove_dir_all(dir).ok();
    assert!(
        matches!(result, Err(DengjenError::PhonemizationError(m)) if m.contains("DENGJEN_JA_DICT_DIR"))
    );
}

#[cfg(feature = "japanese")]
#[test]
fn a_non_japanese_preset_still_phonemizes_when_the_dictionary_variable_is_unset() {
    let _guard = hold_dictionary_var(true);
    let (model, dir) = build_model_with_voices("ja_other_preset", &["af_test", "jf_test"]);
    let result = model.phonemize_text("hello");
    std::fs::remove_dir_all(dir).ok();
    assert!(
        !matches!(result, Err(DengjenError::PhonemizationError(m)) if m.contains("DENGJEN_JA_DICT_DIR"))
    );
}

#[cfg(feature = "japanese")]
#[test]
fn a_dictionary_variable_pointing_nowhere_fails_to_load_naming_the_variable() {
    let _guard = hold_dictionary_var(false);
    std::env::set_var("DENGJEN_JA_DICT_DIR", "/nonexistent-dengjen-ja-dict");
    let result = try_build_model_with_voices("ja_bad_dict", &["jf_test"]);
    let message = result.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(message.contains("DENGJEN_JA_DICT_DIR"), "{message}");
}

#[cfg(feature = "japanese")]
#[test]
fn a_config_without_japanese_voices_loads_without_the_variable() {
    let _guard = hold_dictionary_var(true);
    assert!(try_build_model_with_voices("ja_not_needed", &["af_test"]).is_ok());
}

#[cfg(feature = "japanese")]
#[test]
fn a_japanese_preset_phonemizes_through_the_japanese_g2p() {
    let _guard = hold_dictionary_var(false);
    if std::env::var_os("DENGJEN_JA_DICT_DIR").is_none() {
        return;
    }
    let (model, dir) = build_model_with_voices("ja_g2p", &["jf_test"]);
    let sentences = model.phonemize_text("こんにちは。").unwrap().to_vec();
    assert_eq!(sentences, vec!["koɴnitɕiwa."]);
    std::fs::remove_dir_all(dir).ok();
}

#[cfg(all(feature = "espeak", feature = "japanese"))]
#[test]
fn switching_between_japanese_and_other_presets_picks_the_matching_g2p() {
    let _dict = hold_dictionary_var(false);
    let _espeak = lock_espeak();
    if std::env::var_os("DENGJEN_JA_DICT_DIR").is_none() {
        return;
    }
    let (model, dir) = build_model_with_voices("ja_switch", &["jf_test", "af_test"]);
    let select = |speaker: i64| {
        model
            .set_fallback_synthesis_config(&SynthesisConfig {
                speaker: Some(speaker),
                parameters: HashMap::new(),
            })
            .unwrap()
    };
    let japanese = model.phonemize_text("こんにちは。").unwrap().to_vec();
    select(1);
    let other = model.phonemize_text("こんにちは。").unwrap().to_vec();
    select(0);
    assert_eq!(japanese, vec!["koɴnitɕiwa."]);
    assert_ne!(japanese, other);
    assert_eq!(
        model.phonemize_text("こんにちは。").unwrap().to_vec(),
        japanese
    );
    std::fs::remove_dir_all(dir).ok();
}

#[cfg(all(feature = "espeak", not(feature = "japanese")))]
#[test]
fn a_japanese_preset_still_phonemizes_through_espeak_without_the_feature() {
    let _guard = lock_espeak();
    let (model, dir) = build_model_with_voices("ja_espeak_fallback", &["jf_test"]);
    match model.phonemize_text("こんにちは") {
        Ok(phonemes) => assert!(!phonemes.to_vec().is_empty()),
        Err(dengjen_tts_core::DengjenError::PhonemizationError(msg))
            if dengjen_phonemizer::espeak::test_may_skip_without_data(&msg) => {}
        Err(e) => panic!("phonemization failed: {e}"),
    }
    std::fs::remove_dir_all(dir).ok();
}
