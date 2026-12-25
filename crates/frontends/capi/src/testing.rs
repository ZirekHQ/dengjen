//! Entry points for this crate's integration tests. No C export reaches them.

use crate::voices::{self, DengjenVoice};
use dengjen_tts::DengjenSpeechSynthesizer;

/// Registers `synth` as a voice, as `libdengjenLoadVoiceFromConfigPath` would; null when no
/// handle is left.
pub fn register_synthesizer(synth: DengjenSpeechSynthesizer) -> *mut DengjenVoice {
    voices::register(synth).unwrap_or(std::ptr::null_mut())
}
