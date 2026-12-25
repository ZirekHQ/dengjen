use dengjen_tts_core::{CancellationToken, DengjenError, DengjenModel, ErrorCategory};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

pub type Model = Arc<dyn DengjenModel + Send + Sync>;

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

pub fn base_config() -> Value {
    json!({
        "audio": {"sample_rate": 22050},
        "num_speakers": 1,
        "espeak": {"voice": "en-us"},
        "inference": {"noise_scale": 0.5, "length_scale": 2.0, "noise_w": 0.25},
        "phoneme_id_map": {"_": [3], "^": [1], "$": [2], "a": [4], "b": [5]},
        "phoneme_type": "text"
    })
}

/// A voice folder in its own temporary directory; the config is written on each load.
pub struct Voice {
    pub dir: TempDir,
    pub config: Value,
}

impl Voice {
    pub fn empty() -> Self {
        Voice {
            dir: tempfile::tempdir().unwrap(),
            config: base_config(),
        }
    }

    pub fn one_shot(model: &str) -> Self {
        let voice = Self::empty();
        voice.copy(model, "voice.onnx");
        voice
    }

    pub fn streaming(encoder: &str, decoder: &str) -> Self {
        let mut voice = Self::empty().set("streaming", json!(true));
        voice.config["hop_length"] = json!(4);
        voice.copy(encoder, "encoder.onnx");
        voice.copy(decoder, "decoder.onnx");
        voice
    }

    pub fn set(mut self, key: &str, value: Value) -> Self {
        self.config[key] = value;
        self
    }

    pub fn copy(&self, fixture_name: &str, as_name: &str) {
        let source = fixture(&format!("{fixture_name}.onnx"));
        std::fs::copy(source, self.dir.path().join(as_name)).unwrap();
    }

    pub fn config_path(&self) -> PathBuf {
        let path = self.dir.path().join("voice.onnx.json");
        std::fs::write(&path, self.config.to_string()).unwrap();
        path
    }

    pub fn load(&self) -> Model {
        dengjen_tts_piper::from_config_path(&self.config_path()).expect("voice loads")
    }

    pub fn load_error(&self) -> DengjenError {
        load_error(&self.config_path())
    }
}

pub fn load_error(config_path: &Path) -> DengjenError {
    match dengjen_tts_piper::from_config_path(config_path) {
        Ok(_) => panic!("the voice loaded"),
        Err(error) => error,
    }
}

#[track_caller]
pub fn assert_error(error: &DengjenError, category: ErrorCategory, part: &str) {
    assert_eq!(error.category(), category, "{error}");
    assert!(error.to_string().contains(part), "{error}");
}

pub fn speak(model: &Model, phonemes: &str) -> Vec<f32> {
    let audio = model.speak_one_sentence(phonemes.to_string()).unwrap();
    audio.samples.into_vec()
}

pub fn chunks(model: &Model, phonemes: &str, size: usize, padding: usize) -> Vec<Vec<f32>> {
    model
        .stream_synthesis(
            phonemes.to_string(),
            size,
            padding,
            CancellationToken::new(),
        )
        .unwrap()
        .map(|chunk| chunk.unwrap().into_vec())
        .collect()
}

pub fn set_length_scale(model: &Model, length_scale: f32) {
    let mut config = model.get_fallback_synthesis_config().unwrap().unwrap();
    config
        .parameters
        .insert("length_scale".to_string(), length_scale);
    model.set_fallback_synthesis_config(&config).unwrap();
}

pub fn ramp(range: std::ops::Range<usize>) -> Vec<f32> {
    range.map(|n| n as f32).collect()
}
