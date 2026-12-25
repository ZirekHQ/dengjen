//! Speaks with installed Piper voices through the dengjen engine.

use std::path::{Path, PathBuf};

use dengjen_core::{initialize, RuntimeSetup};
use dengjen_tts::{AudioOutputConfig, DengjenModel, DengjenSpeechSynthesizer, StreamMode};
use dengjen_voice_loader::load_piper_voice;
use dengjen_voices::{config_path, PIPER_MODEL_TYPE};

use crate::backend::{Audio, Backend, Chunks, VoiceInfo};
use crate::settings::Settings;
use crate::voices::{installed_keys, language_of, pick_voice};

const SUGGESTED_VOICE: &str = "ku_TR-berfin_renas-medium";

/// Starts the inference runtime. [`Engine`] calls it once, during `INIT`.
pub type StartRuntime = fn() -> Result<(), String>;

/// Creates the process-wide ONNX Runtime environment on the CPU. A second call fails.
pub fn start_runtime() -> Result<(), String> {
    let providers = vec![ort::ep::CPU::default().build()];
    initialize(RuntimeSetup::new("dengjen").with_providers(providers)).map_err(message)
}

/// Speaks with the Piper voices installed in one directory. Keeps the last voice loaded, and reads
/// the directory again for each request, so a newly installed voice needs no restart.
pub struct Engine {
    voices_dir: PathBuf,
    start_runtime: StartRuntime,
    loaded: Option<LoadedVoice>,
}

struct LoadedVoice {
    key: String,
    sample_rate: u32,
    synthesizer: DengjenSpeechSynthesizer,
}

impl Engine {
    pub fn new(voices_dir: PathBuf, start_runtime: StartRuntime) -> Self {
        Self {
            voices_dir,
            start_runtime,
            loaded: None,
        }
    }

    fn no_voices(&self) -> String {
        format!(
            "no voices installed in {}; install one with `dengjen voices install {SUGGESTED_VOICE}`",
            self.voices_dir.display()
        )
    }

    /// Loads the voice unless it is the loaded one. A failed load keeps the loaded voice.
    fn voice(&mut self, key: &str) -> Result<&LoadedVoice, String> {
        let voice = match self.loaded.take_if(|voice| voice.key == key) {
            Some(voice) => voice,
            None => LoadedVoice::load(&self.voices_dir, key)?,
        };
        Ok(self.loaded.insert(voice))
    }
}

impl LoadedVoice {
    fn load(voices_dir: &Path, key: &str) -> Result<Self, String> {
        let config = config_path(voices_dir, PIPER_MODEL_TYPE, key);
        let model = load_piper_voice(&config).map_err(message)?;
        let synthesizer = DengjenSpeechSynthesizer::new(model).map_err(message)?;
        let output = synthesizer.audio_output_info().map_err(message)?;
        if output.num_channels != 1 {
            return Err(format!("unsupported channel count {}", output.num_channels));
        }
        Ok(Self {
            key: key.to_owned(),
            sample_rate: u32::try_from(output.sample_rate).map_err(message)?,
            synthesizer,
        })
    }

    fn speak(&self, text: &str, settings: &Settings) -> Result<Chunks<'_>, String> {
        let sample_rate = self.sample_rate;
        let output = Some(output_config(settings));
        let chunks = self
            .synthesizer
            .synthesize_samples(text.to_owned(), output, StreamMode::Lazy)
            .map_err(message)?;
        Ok(Box::new(chunks.map(move |chunk| {
            let samples = chunk.map_err(message)?.to_i16_vec();
            Ok(Audio {
                sample_rate,
                samples,
            })
        })))
    }
}

impl Backend for Engine {
    /// Succeeds without voices: Speech Dispatcher never retries a module that failed `INIT`, and
    /// the user can still install one.
    fn init(&mut self) -> Result<String, String> {
        (self.start_runtime)()?;
        let status = match installed_keys(&self.voices_dir).len() {
            0 => self.no_voices(),
            count => format!("{count} voice(s) in {}", self.voices_dir.display()),
        };
        Ok(format!("dengjen: {status}"))
    }

    fn voices(&self) -> Vec<VoiceInfo> {
        installed_keys(&self.voices_dir)
            .into_iter()
            .map(|name| VoiceInfo {
                language: language_of(&name),
                name,
                variant: "none".to_owned(),
            })
            .collect()
    }

    fn unavailable(&self) -> Option<String> {
        installed_keys(&self.voices_dir)
            .is_empty()
            .then(|| self.no_voices())
    }

    fn synthesize<'a>(&'a mut self, text: &str, settings: &Settings) -> Result<Chunks<'a>, String> {
        let keys = installed_keys(&self.voices_dir);
        let key = pick_voice(&keys, settings).ok_or_else(|| self.no_voices())?;
        self.voice(key)?.speak(text, settings)
    }
}

fn output_config(settings: &Settings) -> AudioOutputConfig {
    AudioOutputConfig {
        rate: settings.engine_rate(),
        volume: settings.engine_volume(),
        pitch: settings.engine_pitch(),
        appended_silence_ms: None,
    }
}

/// Turns an error into the text that a reply or a log line carries.
fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
