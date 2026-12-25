//! Speaks with the real Piper voices in the folder that `DENGJEN_PIPER_TEST_VOICES` names.
//! An unset variable skips the tests. A named voice that fails to load fails them.

use crate::common::{chunks, speak, Model};
use std::path::PathBuf;

const PHONEMES: &str = "həlˈoʊ wˈɜːld.";
const VOICES_VARIABLE: &str = "DENGJEN_PIPER_TEST_VOICES";

fn voice_config(relative: &str) -> Option<PathBuf> {
    let root = std::env::var_os(VOICES_VARIABLE).map(PathBuf::from);
    if root.is_none() {
        println!("SKIP: {VOICES_VARIABLE} is not set");
    }
    root.map(|root| root.join(relative))
}

fn load_without_noise(config: PathBuf) -> Model {
    let model = dengjen_tts_piper::from_config_path(&config)
        .unwrap_or_else(|error| panic!("real voice {}: {error}", config.display()));
    let mut synth = model.get_fallback_synthesis_config().unwrap().unwrap();
    synth.parameters.insert("noise_scale".into(), 0.0);
    synth.parameters.insert("noise_w".into(), 0.0);
    model.set_fallback_synthesis_config(&synth).unwrap();
    model
}

fn peak(samples: &[f32]) -> f32 {
    assert!(samples.iter().all(|s| s.is_finite()), "non-finite sample");
    samples.iter().fold(0.0, |max, s| max.max(s.abs()))
}

#[test]
fn rule171_the_std_voice_speaks_the_same_audio_each_time() {
    let Some(config) = voice_config("std/model.onnx.json") else {
        return;
    };
    let model = load_without_noise(config);
    let samples = speak(&model, PHONEMES);
    assert_eq!(samples.len(), 17408);
    assert!(peak(&samples) > 0.1);
    assert_eq!(speak(&model, PHONEMES), samples);
}

#[test]
fn rule032_the_rt_voice_streams_the_audio_of_a_one_shot_decode() {
    let Some(config) = voice_config("rt/config.json") else {
        return;
    };
    let model = load_without_noise(config);
    let sentence = [PHONEMES; 8].join(" ");
    let whole = speak(&model, &sentence);
    let streamed = chunks(&model, &sentence, 45, 20);
    assert!(streamed.len() > 1);
    assert_eq!(whole.len(), 130304);
    assert_eq!(streamed.concat().len(), whole.len());
    let joined = streamed.concat();
    let worst = joined.iter().zip(&whole).map(|(a, b)| (a - b).abs());
    assert!(worst.fold(0.0, f32::max) < 0.01);
    assert!(peak(&whole) > 0.1);
    assert!(peak(&joined) > 0.1);
}
