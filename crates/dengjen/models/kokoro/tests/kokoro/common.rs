//! A Kokoro voice in a temporary folder, built from an echo network.
//!
//! The `echo` network returns its inputs as audio: every token id, then the first and last value of
//! the style row, then the speed. In a style file, every value of row `r` is `r + 1000 * v`, where
//! `v` is the position of the voice in the config.

use dengjen_tts_core::{DengjenError, DengjenModel, SynthesisConfig};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

pub const STYLE_ROWS: usize = 510;
pub const STYLE_WIDTH: usize = 256;

pub type Model = Arc<dyn DengjenModel + Send + Sync>;

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Style file bytes: every value of row `r` is `r + offset`.
pub fn style_bytes(offset: f32) -> Vec<u8> {
    (0..STYLE_ROWS)
        .flat_map(|row| std::iter::repeat_n(row as f32 + offset, STYLE_WIDTH))
        .flat_map(f32::to_le_bytes)
        .collect()
}

fn default_config(voices: &[&str]) -> Value {
    json!({
        "model_type": "kokoro",
        "model_path": "model.onnx",
        "voices_dir": "voices",
        "vocab_path": "tokenizer.json",
        "sample_rate": 24000,
        "voices": voices,
    })
}

pub struct Voice {
    pub dir: TempDir,
    pub config: Value,
}

impl Voice {
    /// Vocabulary: `$` 0, space 1, `a` 2, `b` 3, `ab` 4, `c` 5.
    pub fn new(network: &str, voices: &[&str]) -> Self {
        let voice = Self {
            dir: tempfile::tempdir().unwrap(),
            config: default_config(voices),
        };
        let network = fixture(&format!("{network}.onnx"));
        std::fs::copy(network, voice.path("model.onnx")).unwrap();
        std::fs::create_dir(voice.path("voices")).unwrap();
        for (index, name) in voices.iter().enumerate() {
            let styles = style_bytes(1000.0 * index as f32);
            voice.write(&format!("voices/{name}.bin"), &styles);
        }
        voice.vocab(json!({"$": 0, " ": 1, "a": 2, "b": 3, "ab": 4, "c": 5}))
    }

    pub fn set(mut self, key: &str, value: Value) -> Self {
        self.config[key] = value;
        self
    }

    pub fn vocab(self, symbols: Value) -> Self {
        let content = json!({"model": {"vocab": symbols}}).to_string();
        self.write("tokenizer.json", content.as_bytes());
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
        dengjen_tts_kokoro::from_config_path(&self.config_path()).unwrap()
    }

    pub fn load_error(&self) -> DengjenError {
        dengjen_tts_kokoro::from_config_path(&self.config_path())
            .err()
            .expect("the voice must not load")
    }
}

pub fn speaker(id: i64) -> SynthesisConfig {
    SynthesisConfig {
        speaker: Some(id),
        ..Default::default()
    }
}
