//! A voice's network files stay inside the voice folder.
#![cfg(unix)]

use crate::common::{fixture, speak, Voice};
use dengjen_tts_core::ErrorCategory;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn assert_outside_link_refused(voice: Voice, file: &str, target: &str) {
    let outside = tempfile::tempdir().unwrap();
    let real = outside.path().join("network.onnx");
    std::fs::copy(fixture(&format!("{target}.onnx")), &real).unwrap();
    let link = voice.dir.path().join(file);
    let _ = std::fs::remove_file(&link);
    symlink(&real, &link).unwrap();
    let error = voice.load_error();
    assert_eq!(
        error.category(),
        ErrorCategory::InvalidConfiguration,
        "{error}"
    );
}

#[test]
fn rule089_a_model_link_leaving_the_voice_folder_is_refused() {
    assert_outside_link_refused(Voice::empty(), "voice.onnx", "constant_outside");
}

#[test]
fn rule089_an_encoder_link_leaving_the_voice_folder_is_refused() {
    let voice = Voice::streaming("frames_encoder", "frames_decoder_hop4");
    assert_outside_link_refused(voice, "encoder.onnx", "frames_encoder");
}

#[test]
fn rule089_a_decoder_link_leaving_the_voice_folder_is_refused() {
    let voice = Voice::streaming("frames_encoder", "frames_decoder_hop4");
    assert_outside_link_refused(voice, "decoder.onnx", "frames_decoder_hop4");
}

#[derive(Default, Debug)]
struct Outcomes {
    inside: usize,
    outside: usize,
    refused: usize,
    other: usize,
}

fn load_once(config: &std::path::Path, seen: &mut Outcomes) {
    match dengjen_tts_piper::from_config_path(config) {
        Ok(model) if speak(&model, "a") == [0.25; 4] => seen.inside += 1,
        Ok(_) => seen.outside += 1,
        Err(error) if error.category() == ErrorCategory::InvalidConfiguration => seen.refused += 1,
        Err(_) => seen.other += 1,
    }
}

/// Stops the swap thread also when the load loop panics.
struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Alternates `voice.onnx`, by atomic rename, between the inside file and a link leading outside.
fn swap_until(stop: &AtomicBool, dir: &std::path::Path, outside: &std::path::Path) {
    let (model, next) = (dir.join("voice.onnx"), dir.join("next"));
    while !stop.load(Ordering::Relaxed) {
        symlink(outside, &next).unwrap();
        std::fs::rename(&next, &model).unwrap();
        std::thread::sleep(Duration::from_micros(300));
        std::fs::hard_link(dir.join("inside"), &next).unwrap();
        std::fs::rename(&next, &model).unwrap();
        std::thread::sleep(Duration::from_micros(300));
    }
}

/// Keeps loading for two seconds, then until both an inside load and a refusal appear, for at
/// most a minute.
fn keep_loading(elapsed: Duration, seen: &Outcomes) -> bool {
    let both = seen.inside > 0 && seen.refused > 0;
    elapsed < Duration::from_secs(2) || (!both && elapsed < Duration::from_secs(60))
}

#[test]
fn rule089_swapping_the_model_for_an_outside_link_never_loads_the_outside_model() {
    let voice = Voice::one_shot("constant_inside");
    voice.copy("constant_inside", "inside");
    let config = voice.config_path();
    let outside = fixture("constant_outside.onnx");
    let (stop, mut seen) = (AtomicBool::new(false), Outcomes::default());
    std::thread::scope(|scope| {
        scope.spawn(|| swap_until(&stop, voice.dir.path(), &outside));
        let _stop = StopOnDrop(&stop);
        let start = Instant::now();
        while keep_loading(start.elapsed(), &seen) {
            load_once(&config, &mut seen);
        }
    });
    assert_eq!(seen.outside, 0, "{seen:?}");
    assert_eq!(seen.other, 0, "{seen:?}");
    assert!(seen.inside > 0 && seen.refused > 0, "{seen:?}");
}
