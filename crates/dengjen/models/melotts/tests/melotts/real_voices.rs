//! Speaks with the real MeloTTS voice that `DENGJEN_MELOTTS_TEST_VOICE_CONFIG` names.
//! An unset variable skips the test. A named voice that fails to load fails it.

use crate::audio::speak;
use crate::common::{parameters, Model};
use std::path::PathBuf;

const VOICE_VARIABLE: &str = "DENGJEN_MELOTTS_TEST_VOICE_CONFIG";
const PHONEMES: &str = "hh:_\nah:_\nl:_\now:_\n,:_\nw:_\ner:_\nl:_\nd:_\n.:_";
const SAMPLES: usize = 60928;

fn config_path() -> Option<PathBuf> {
    let config = std::env::var_os(VOICE_VARIABLE).map(PathBuf::from);
    if config.is_none() {
        println!("SKIP: {VOICE_VARIABLE} is not set");
    }
    config
}

fn quiet_voice() -> Option<Model> {
    let config = config_path()?;
    let model = dengjen_tts_melotts::from_config_path(&config)
        .unwrap_or_else(|error| panic!("real voice {}: {error}", config.display()));
    let silent_noise = parameters(&[("noise_scale", 0.0), ("noise_scale_w", 0.0)]);
    model.set_fallback_synthesis_config(&silent_noise).unwrap();
    Some(model)
}

#[test]
fn the_real_voice_speaks_a_known_amount_of_audio() {
    let Some(model) = quiet_voice() else {
        return;
    };
    let samples = speak(&model, PHONEMES);
    assert_eq!(model.audio_output_info().unwrap().sample_rate, 44100);
    assert!(samples.iter().all(|s| s.is_finite()));
    let peak = samples.iter().fold(0.0f32, |max, s| max.max(s.abs()));
    assert!(
        peak > 0.05,
        "silent: peak {peak}, {} samples",
        samples.len()
    );
    assert_eq!(samples.len(), SAMPLES);
    assert_eq!(speak(&model, PHONEMES), samples, "the same call differs");
}
