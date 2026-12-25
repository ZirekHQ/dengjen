//! The synthesis settings of a MeloTTS voice.

use dengjen_tts_core::SynthesisConfig;
use std::collections::HashMap;

const NOISE_SCALE: &str = "noise_scale";
const LENGTH_SCALE: &str = "length_scale";
const NOISE_SCALE_W: &str = "noise_scale_w";

/// The speaker and the parameters of one synthesis run.
///
/// The conversion from [`SynthesisConfig`] sets missing parameters to 0 and drops unknown ones.
pub struct MeloSynthesisConfig {
    pub speaker: Option<i64>,
    pub noise_scale: f32,
    pub length_scale: f32,
    pub noise_scale_w: f32,
}

impl MeloSynthesisConfig {
    /// These settings, with each value that `overrides` holds in place of the own one.
    pub(crate) fn overridden_by(&self, overrides: &SynthesisConfig) -> Self {
        let parameter = |name, own| overrides.parameters.get(name).copied().unwrap_or(own);
        Self {
            speaker: overrides.speaker.or(self.speaker),
            noise_scale: parameter(NOISE_SCALE, self.noise_scale),
            length_scale: parameter(LENGTH_SCALE, self.length_scale),
            noise_scale_w: parameter(NOISE_SCALE_W, self.noise_scale_w),
        }
    }
}

impl From<&MeloSynthesisConfig> for SynthesisConfig {
    fn from(config: &MeloSynthesisConfig) -> Self {
        SynthesisConfig {
            speaker: config.speaker,
            parameters: HashMap::from([
                (NOISE_SCALE.to_string(), config.noise_scale),
                (LENGTH_SCALE.to_string(), config.length_scale),
                (NOISE_SCALE_W.to_string(), config.noise_scale_w),
            ]),
        }
    }
}

impl From<&SynthesisConfig> for MeloSynthesisConfig {
    fn from(config: &SynthesisConfig) -> Self {
        let zero = MeloSynthesisConfig {
            speaker: None,
            noise_scale: 0.0,
            length_scale: 0.0,
            noise_scale_w: 0.0,
        };
        zero.overridden_by(config)
    }
}
