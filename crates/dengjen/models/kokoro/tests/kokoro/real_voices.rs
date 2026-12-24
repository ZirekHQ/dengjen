//! Speaks with the real Kokoro v1.0 voice that `DENGJEN_KOKORO_TEST_VOICE_CONFIG` names.
//! An unset variable skips the test. A named voice that fails to load fails it.

use crate::audio::{real_voice_config, speak};
use crate::common::{speaker, Model};
use dengjen_tts_core::CancellationToken;

const PHONEMES: &str = "həlˈoʊ wˈɜːld.";
const AF_HEART: i64 = 3;
const AM_ADAM: i64 = 11;
const SAMPLES: usize = 40200;

fn voice(id: i64) -> Option<Model> {
    let config = real_voice_config()?;
    let model = dengjen_tts_kokoro::from_config_path(&config)
        .unwrap_or_else(|error| panic!("real voice {}: {error}", config.display()));
    model.set_fallback_synthesis_config(&speaker(id)).unwrap();
    Some(model)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |max, s| max.max(s.abs()))
}

#[test]
fn rule022_the_real_voice_speaks_a_known_amount_of_audio() {
    let Some(model) = voice(AF_HEART) else {
        return;
    };
    let audio = model.speak_one_sentence(PHONEMES.to_string()).unwrap();
    assert_eq!(audio.info.sample_rate, 24000);
    assert!(peak(audio.samples.as_slice()) > 0.1);
    assert_eq!(audio.len(), SAMPLES);
}

#[test]
fn rule169_two_real_voices_sound_different() {
    let Some(model) = voice(AF_HEART) else {
        return;
    };
    let first = speak(&model, PHONEMES);
    model
        .set_fallback_synthesis_config(&speaker(AM_ADAM))
        .unwrap();
    let second = speak(&model, PHONEMES);
    assert!(peak(&second) > 0.1);
    assert_ne!(first, second);
}

#[test]
fn rule079_the_real_voice_streams_the_one_shot_audio() {
    let Some(model) = voice(AF_HEART) else {
        return;
    };
    let whole = speak(&model, PHONEMES);
    assert_eq!(speak(&model, PHONEMES), whole, "the same call differs");
    let token = CancellationToken::new();
    let stream = model
        .stream_synthesis(PHONEMES.to_string(), 45, 0, token)
        .unwrap();
    let joined: Vec<f32> = stream.flat_map(|c| c.unwrap().into_vec()).collect();
    assert_eq!(joined, whole);
}
