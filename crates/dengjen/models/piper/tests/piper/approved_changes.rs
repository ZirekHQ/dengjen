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

/// Replaces `voice.onnx`, by atomic rename, with a link to `outside`.
fn link_outside(dir: &std::path::Path, outside: &std::path::Path) {
    symlink(outside, dir.join("next")).unwrap();
    std::fs::rename(dir.join("next"), dir.join("voice.onnx")).unwrap();
}

/// Replaces `voice.onnx`, by atomic rename, with the inside file.
fn restore_inside(dir: &std::path::Path) {
    std::fs::hard_link(dir.join("inside"), dir.join("next")).unwrap();
    std::fs::rename(dir.join("next"), dir.join("voice.onnx")).unwrap();
}

fn swap_until(stop: &AtomicBool, dir: &std::path::Path, outside: &std::path::Path) {
    while !stop.load(Ordering::Relaxed) {
        link_outside(dir, outside);
        std::thread::sleep(Duration::from_micros(300));
        restore_inside(dir);
        std::thread::sleep(Duration::from_micros(300));
    }
}

/// Panics unless, with nothing swapping, the inside file loads and the outside link is refused.
fn assert_each_state_alone(
    dir: &std::path::Path,
    config: &std::path::Path,
    outside: &std::path::Path,
) {
    let mut seen = Outcomes::default();
    load_once(config, &mut seen);
    link_outside(dir, outside);
    load_once(config, &mut seen);
    restore_inside(dir);
    assert_eq!((seen.inside, seen.refused), (1, 1), "{seen:?}");
}

#[test]
fn rule089_swapping_the_model_for_an_outside_link_never_loads_the_outside_model() {
    let voice = Voice::one_shot("constant_inside");
    voice.copy("constant_inside", "inside");
    let config = voice.config_path();
    let outside = fixture("constant_outside.onnx");
    assert_each_state_alone(voice.dir.path(), &config, &outside);
    let (stop, mut seen) = (AtomicBool::new(false), Outcomes::default());
    std::thread::scope(|scope| {
        scope.spawn(|| swap_until(&stop, voice.dir.path(), &outside));
        let _stop = StopOnDrop(&stop);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            load_once(&config, &mut seen);
        }
    });
    assert_eq!(seen.outside, 0, "{seen:?}");
    assert_eq!(seen.other, 0, "{seen:?}");
}
