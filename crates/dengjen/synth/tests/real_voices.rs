//! Real Piper voices, from `$DENGJEN_TTS_TEST_VOICES` or `<crate>/models`.
//!
//! A test skips only when the variable is unset and no file of its voice exists. A voice that is
//! incomplete or does not load fails the test.
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use dengjen_tts::{AudioOutputConfig, CancellationToken, DengjenModel, DengjenSpeechSynthesizer};

const TEXT: &str = "Hello world. This is a short test.";
const VOICES_VARIABLE: &str = "DENGJEN_TTS_TEST_VOICES";

fn voice_folder(files: &[&str]) -> Option<PathBuf> {
    let configured = std::env::var_os(VOICES_VARIABLE).map(PathBuf::from);
    let is_configured = configured.is_some();
    let base =
        configured.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models"));
    let missing: Vec<_> = files.iter().filter(|f| !base.join(f).is_file()).collect();
    if !is_configured && missing.len() == files.len() {
        println!("skipping: no voice files {files:?} in {}", base.display());
        return None;
    }
    assert!(
        missing.is_empty(),
        "missing voice files {missing:?} in {}",
        base.display()
    );
    Some(base)
}

type Model = Arc<dyn DengjenModel + Send + Sync>;

fn load(config: PathBuf) -> Model {
    dengjen_tts_piper::from_config_path(&config)
        .unwrap_or_else(|e| panic!("voice {} failed to load: {e}", config.display()))
}

fn std_voice() -> Option<DengjenSpeechSynthesizer> {
    static MODEL: OnceLock<Model> = OnceLock::new();
    let base = voice_folder(&["std/model.onnx", "std/model.onnx.json"])?;
    let model = MODEL.get_or_init(|| load(base.join("std/model.onnx.json")));
    Some(DengjenSpeechSynthesizer::new(Arc::clone(model)).expect("synthesizer"))
}

fn rt_voice() -> Option<DengjenSpeechSynthesizer> {
    static MODEL: OnceLock<Model> = OnceLock::new();
    let base = voice_folder(&["rt/encoder.onnx", "rt/decoder.onnx", "rt/config.json"])?;
    let model = MODEL.get_or_init(|| load(base.join("rt/config.json")));
    Some(DengjenSpeechSynthesizer::new(Arc::clone(model)).expect("synthesizer"))
}

fn assert_speech(samples: &[f32]) {
    assert!(
        (10_000..600_000).contains(&samples.len()),
        "{} samples",
        samples.len()
    );
    assert!(samples.iter().all(|s| s.is_finite()));
    let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.05, "peak {peak}");
}

#[test]
fn lazy_stream_speaks_the_text() {
    let Some(voice) = std_voice() else { return };
    let items = voice.synthesize_lazy(TEXT.to_string(), None).expect("lazy");
    let samples: Vec<f32> = items.flat_map(|a| a.expect("ok").into_vec()).collect();
    assert_speech(&samples);
}

#[test]
fn parallel_stream_speaks_the_text_with_a_config() {
    let Some(voice) = std_voice() else { return };
    let config = AudioOutputConfig {
        rate: Some(60),
        volume: Some(90),
        pitch: None,
        appended_silence_ms: Some(200),
    };
    let items = voice
        .synthesize_parallel(TEXT.to_string(), Some(config))
        .expect("parallel");
    let samples: Vec<f32> = items.flat_map(|a| a.expect("ok").into_vec()).collect();
    assert_speech(&samples);
}

#[test]
fn realtime_stream_speaks_the_text() {
    let Some(voice) = rt_voice() else { return };
    let stream = voice
        .synthesize_streamed(TEXT.to_string(), None, 45, 3, CancellationToken::new())
        .expect("realtime");
    let samples: Vec<f32> = stream.flat_map(|a| a.expect("ok").into_vec()).collect();
    assert_speech(&samples);
}

#[test]
fn realtime_stream_with_a_config_speaks_the_text() {
    let Some(voice) = rt_voice() else { return };
    let config = AudioOutputConfig {
        rate: None,
        volume: Some(80),
        pitch: Some(55),
        appended_silence_ms: None,
    };
    let stream = voice
        .synthesize_streamed(
            TEXT.to_string(),
            Some(config),
            45,
            3,
            CancellationToken::new(),
        )
        .expect("realtime");
    let samples: Vec<f32> = stream.flat_map(|a| a.expect("ok").into_vec()).collect();
    assert_speech(&samples);
}
