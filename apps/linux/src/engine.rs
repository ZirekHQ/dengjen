//! Loads installed Piper voices and synthesizes one sentence or a whole text.

use std::fmt;
use std::num::TryFromIntError;
use std::path::{Path, PathBuf};

use dengjen_core::{initialize, RuntimeSetup, RuntimeSetupError};
use dengjen_tts::{
    AudioOutputConfig, DengjenError, DengjenModel, DengjenSpeechSynthesizer, StreamMode,
};
use dengjen_voice_loader::load_piper_voice;

use crate::voices::config_path;

/// Why the engine could not start, load a voice or synthesize.
#[derive(Debug)]
pub enum EngineError {
    /// The shared ONNX Runtime environment could not be set up.
    Runtime(RuntimeSetupError),
    /// The voice could not be loaded or queried, so no text can be read with it.
    Load(DengjenError),
    /// Synthesizing with a loaded voice failed.
    Speech(DengjenError),
    /// The thread that makes the speech ended, so nothing can be read until a restart.
    WorkerStopped,
    /// The voice's channel count does not fit in `u16`.
    UnsupportedChannels(usize),
    /// The voice's sample rate does not fit in `u32`.
    SampleRate(TryFromIntError),
    /// A failure described only by its message, for `Synth` implementations other than
    /// [`Engine`].
    Other(String),
    /// A `Synth` stopped waiting for speech because a command arrived; nothing failed, and the
    /// same text may be asked for again.
    Interrupted,
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runtime(error) => error.fmt(f),
            Self::Load(error) | Self::Speech(error) => error.fmt(f),
            Self::WorkerStopped => f.write_str("the speech worker stopped"),
            Self::UnsupportedChannels(count) => write!(f, "unsupported channel count {count}"),
            Self::SampleRate(error) => error.fmt(f),
            Self::Other(message) => f.write_str(message),
            Self::Interrupted => f.write_str("speech gave way to a command"),
        }
    }
}

impl std::error::Error for EngineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Runtime(error) => Some(error),
            Self::Load(error) | Self::Speech(error) => Some(error),
            Self::SampleRate(error) => Some(error),
            Self::UnsupportedChannels(_)
            | Self::Other(_)
            | Self::Interrupted
            | Self::WorkerStopped => None,
        }
    }
}

impl From<DengjenError> for EngineError {
    fn from(error: DengjenError) -> Self {
        Self::Speech(error)
    }
}

/// Sets up the process-wide ONNX Runtime environment on the CPU. Call once, before the first
/// [`Engine::speak`] or [`Engine::save`]; a second call fails.
pub fn start_runtime() -> Result<(), EngineError> {
    let providers = vec![ort::ep::CPU::default().build()];
    initialize(RuntimeSetup::new("dengjen").with_providers(providers)).map_err(EngineError::Runtime)
}

/// Speech settings for a reading: taken from the window when it starts, and changed by
/// [`crate::reader::Command::Tune`] while it runs. `None` keeps the voice's own
/// rate or pitch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    pub key: String,
    pub rate: Option<u8>,
    pub pitch: Option<u8>,
}

impl Voice {
    fn output(&self) -> AudioOutputConfig {
        AudioOutputConfig {
            rate: self.rate,
            volume: None,
            pitch: self.pitch,
            appended_silence_ms: None,
        }
    }
}

/// The 16-bit samples of one sentence, `channels` interleaved per frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

struct Loaded {
    key: String,
    synth: DengjenSpeechSynthesizer,
}

/// Synthesizes with one loaded voice at a time, from the voices under one directory.
pub struct Engine {
    voices_dir: PathBuf,
    loaded: Option<Loaded>,
}

impl Engine {
    pub fn new(voices_dir: PathBuf) -> Self {
        Self {
            voices_dir,
            loaded: None,
        }
    }

    /// The key of the loaded voice. A failed switch leaves no voice loaded.
    pub fn loaded_voice(&self) -> Option<&str> {
        self.loaded.as_ref().map(|loaded| loaded.key.as_str())
    }

    /// The synthesizer for voice `key`; the previous voice is dropped before a new one loads.
    fn synthesizer(&mut self, key: &str) -> Result<&DengjenSpeechSynthesizer, EngineError> {
        let loaded = match self.loaded.take().filter(|loaded| loaded.key == key) {
            Some(loaded) => loaded,
            None => Loaded {
                key: key.to_owned(),
                synth: self.load(key).map_err(EngineError::Load)?,
            },
        };
        Ok(&self.loaded.insert(loaded).synth)
    }

    fn load(&self, key: &str) -> Result<DengjenSpeechSynthesizer, DengjenError> {
        DengjenSpeechSynthesizer::new(load_piper_voice(&config_path(&self.voices_dir, key))?)
    }

    /// The whole audio of one sentence.
    pub fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        let synth = self.synthesizer(&voice.key)?;
        let info = synth.audio_output_info().map_err(EngineError::Load)?;
        let channels = u16::try_from(info.num_channels)
            .map_err(|_| EngineError::UnsupportedChannels(info.num_channels))?;
        let sample_rate = u32::try_from(info.sample_rate).map_err(EngineError::SampleRate)?;
        let samples = synth
            .synthesize_samples(text.to_owned(), Some(voice.output()), StreamMode::Lazy)?
            .try_fold(Vec::new(), |mut samples, chunk| {
                samples.extend(chunk?.to_i16_vec());
                Ok::<_, DengjenError>(samples)
            })?;
        Ok(Clip {
            sample_rate,
            channels,
            samples,
        })
    }

    /// Writes the whole text to a WAV file at `path`.
    pub fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        self.synthesizer(&voice.key)?
            .synthesize_to_file(path, text.to_owned(), Some(voice.output()))
            .map_err(EngineError::Speech)
    }
}
