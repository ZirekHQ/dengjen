//! A MeloTTS voice in a temporary folder, built from an echo network.

use dengjen_tts_core::{DengjenError, DengjenModel, SynthesisConfig};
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

/// Phones: `^` 1, `$` 2, `_` 3, `a` 4, `b` 5, `abc` 6, `é中` 7, `zh` 8, `ang` 9.
/// Tones: `_` 20, `1` 21, `2` 22. Speakers: `ann` 0, `bob` 1.
fn default_config() -> Value {
    json!({
        "audio": {"sample_rate": 44100},
        "phonemizer": {"type": "espeak", "voice": "en-us"},
        "phone_id_map": {"^": [1], "$": [2], "_": [3], "a": [4], "b": [5], "abc": [6],
                         "é中": [7], "zh": [8], "ang": [9]},
        "tone_id_map": {"_": 20, "1": 21, "2": 22},
        "speaker_id_map": {"ann": 0, "bob": 1},
        "inference": {"noise_scale": 0.5, "length_scale": 1.5, "noise_scale_w": 0.25},
        "model_path": "model.onnx",
    })
}

pub struct Voice {
    pub dir: TempDir,
    pub config: Value,
}

impl Voice {
    pub fn new(network: &str) -> Self {
        let voice = Self {
            dir: tempfile::tempdir().unwrap(),
            config: default_config(),
        };
        let network = fixture(&format!("{network}.onnx"));
        std::fs::copy(network, voice.path("model.onnx")).unwrap();
        voice
    }

    pub fn set(mut self, key: &str, value: Value) -> Self {
        self.config[key] = value;
        self
    }

    pub fn without(mut self, key: &str) -> Self {
        self.config.as_object_mut().unwrap().remove(key);
        self
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    pub fn write(&self, relative: &str, content: &[u8]) {
        std::fs::write(self.path(relative), content).unwrap();
    }

    pub fn config_path(&self) -> PathBuf {
        self.write("config.json", self.config.to_string().as_bytes());
        self.path("config.json")
    }

    pub fn load(&self) -> Model {
        dengjen_tts_melotts::from_config_path(&self.config_path()).unwrap()
    }

    pub fn load_error(&self) -> DengjenError {
        load_error(&self.config_path())
    }
}

pub fn load_error(config: &Path) -> DengjenError {
    dengjen_tts_melotts::from_config_path(config)
        .err()
        .expect("the voice must not load")
}

pub fn speaker(id: i64) -> SynthesisConfig {
    SynthesisConfig {
        speaker: Some(id),
        ..Default::default()
    }
}

pub fn parameters(values: &[(&str, f32)]) -> SynthesisConfig {
    SynthesisConfig {
        speaker: None,
        parameters: values.iter().map(|&(k, v)| (k.to_string(), v)).collect(),
    }
}
