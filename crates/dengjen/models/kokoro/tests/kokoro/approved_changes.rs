//! The voice's files stay inside the voice folder.
#![cfg(unix)]

use crate::audio::{echoed, speak};
use crate::common::{fixture, style_bytes, Voice};
use dengjen_tts_core::{DengjenError, ErrorCategory};
use serde_json::json;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tempfile::TempDir;

const MIN_RACING_LOADS: usize = 200;
const MAX_RACING_LOADS: usize = 20_000;
const HANG_LIMIT: Duration = Duration::from_secs(60);

const FILES: [&str; 4] = [
    "model.onnx",
    "tokenizer.json",
    "voices/af_x.bin",
    "voices/bf_y.bin",
];

fn voice() -> Voice {
    Voice::new("echo", &["af_x", "bf_y"])
}

/// Moves `relative` to `target` and leaves a link to `link` in its place.
fn relink(voice: &Voice, relative: &str, target: &Path, link: &Path) {
    std::fs::rename(voice.path(relative), target).unwrap();
    symlink(link, voice.path(relative)).unwrap();
}

fn assert_refused(voice: &Voice, category: ErrorCategory) {
    let error = voice.load_error();
    assert_eq!(error.category(), category, "{error}");
}

fn assert_outside_link_refused(relative: &str) {
    let (voice, outside) = (voice(), tempfile::tempdir().unwrap());
    let target = outside.path().join("target");
    relink(&voice, relative, &target, &target);
    assert_refused(&voice, ErrorCategory::InvalidConfiguration);
}

#[test]
fn rule089_a_network_link_leaving_the_voice_folder_is_refused() {
    assert_outside_link_refused("model.onnx");
}

#[test]
fn rule089_a_vocabulary_link_leaving_the_voice_folder_is_refused() {
    assert_outside_link_refused("tokenizer.json");
}

#[test]
fn rule089_a_first_style_link_leaving_the_voice_folder_is_refused() {
    assert_outside_link_refused("voices/af_x.bin");
}

#[test]
fn rule089_a_later_style_link_leaving_the_voice_folder_is_refused() {
    assert_outside_link_refused("voices/bf_y.bin");
}

#[test]
fn rule089_a_voices_folder_link_to_an_outside_folder_is_refused() {
    assert_outside_link_refused("voices");
}

#[test]
fn rule089_a_link_that_leaves_the_folder_and_comes_back_is_refused() {
    for relative in FILES {
        let voice = voice();
        let name = voice.dir.path().file_name().unwrap();
        let climb = if relative.contains('/') {
            "../.."
        } else {
            ".."
        };
        let link = Path::new(climb).join(name).join("target");
        relink(&voice, relative, &voice.path("target"), &link);
        assert_refused(&voice, ErrorCategory::InvalidConfiguration);
    }
}

#[test]
fn rule089_links_that_stay_inside_the_voice_folder_load() {
    let voice = voice();
    for (index, relative) in FILES.iter().enumerate() {
        let name = format!("kept{index}");
        let climb = if relative.contains('/') { ".." } else { "." };
        let link = Path::new(climb).join(&name);
        relink(&voice, relative, &voice.path(&name), &link);
    }
    relink(&voice, "voices", &voice.path("styles"), Path::new("styles"));
    assert_eq!(speak(&voice.load(), "a"), echoed(&[2], 0));
}

#[test]
fn rule089_a_network_with_weights_in_a_separate_file_is_refused() {
    let voice = Voice::new("external_data", &["af_x"]);
    let weights = "external_weights.data";
    std::fs::copy(fixture(weights), voice.path(weights)).unwrap();
    assert_refused(&voice, ErrorCategory::FailedToLoadResource);
}

fn make_fifo(path: &Path) {
    let status = std::process::Command::new("mkfifo").arg(path).status();
    assert!(status.unwrap().success());
}

fn load_within_limit(config: PathBuf) -> Option<DengjenError> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let error = dengjen_tts_kokoro::from_config_path(&config).err();
        sender.send(error)
    });
    receiver.recv_timeout(HANG_LIMIT).expect("loading hangs")
}

fn assert_replacement_refused(relative: &str, create: fn(&Path)) {
    let voice = voice();
    std::fs::remove_file(voice.path(relative)).unwrap();
    create(&voice.path(relative));
    let error = load_within_limit(voice.config_path()).expect("the voice must not load");
    assert_eq!(
        error.category(),
        ErrorCategory::FailedToLoadResource,
        "{error}"
    );
}

fn make_dir(path: &Path) {
    std::fs::create_dir(path).unwrap();
}

#[test]
fn rule109_a_style_path_that_is_a_directory_is_refused() {
    assert_replacement_refused("voices/af_x.bin", make_dir);
}

#[test]
fn rule109_a_vocabulary_path_that_is_a_directory_is_refused() {
    assert_replacement_refused("tokenizer.json", make_dir);
}

#[test]
fn rule109_a_style_path_that_is_a_fifo_is_refused_without_hanging() {
    assert_replacement_refused("voices/af_x.bin", make_fifo);
}

#[test]
fn rule109_a_vocabulary_path_that_is_a_fifo_is_refused_without_hanging() {
    assert_replacement_refused("tokenizer.json", make_fifo);
}

#[derive(Default, Debug)]
struct Outcomes {
    inside: usize,
    outside: usize,
    refused: usize,
    other: usize,
}

impl Outcomes {
    fn loads(&self) -> usize {
        self.inside + self.outside + self.refused + self.other
    }

    /// Whether both link targets were seen in enough loads, or no load can change the verdict.
    fn is_settled(&self) -> bool {
        let both = self.inside > 0 && self.refused > 0;
        let failed = self.outside + self.other > 0 || self.loads() >= MAX_RACING_LOADS;
        failed || (both && self.loads() >= MIN_RACING_LOADS)
    }
}

fn load_once(config: &Path, seen: &mut Outcomes) {
    match dengjen_tts_kokoro::from_config_path(config) {
        Ok(model) if speak(&model, "a") == echoed(&[2], 0) => seen.inside += 1,
        Ok(_) => seen.outside += 1,
        Err(error) if error.category() == ErrorCategory::InvalidConfiguration => seen.refused += 1,
        Err(_) => seen.other += 1,
    }
}

/// Replaces `link`, by atomic rename, with links to `inside` and to `outside` in turn.
fn swap_until(stop: &AtomicBool, link: &Path, inside: &Path, outside: &Path) {
    let next = link.with_extension("next");
    for target in [outside, inside].into_iter().cycle() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        symlink(target, &next).unwrap();
        std::fs::rename(&next, link).unwrap();
        std::thread::sleep(Duration::from_micros(300));
    }
}

fn race(config: &Path, link: &Path, inside: &Path, outside: &Path) -> Outcomes {
    let (stop, mut seen) = (AtomicBool::new(false), Outcomes::default());
    std::thread::scope(|scope| {
        scope.spawn(|| swap_until(&stop, link, inside, outside));
        while !seen.is_settled() {
            load_once(config, &mut seen);
        }
        stop.store(true, Ordering::Relaxed);
    });
    seen
}

fn load_during_swaps(voice: &Voice, relative: &str, outside: &Path) {
    let link = voice.path(relative);
    let inside = Path::new("inside");
    relink(voice, relative, &link.with_file_name(inside), inside);
    let seen = race(&voice.config_path(), &link, inside, outside);
    assert_eq!((seen.outside, seen.other), (0, 0), "{seen:?}");
    assert!(seen.inside > 0 && seen.refused > 0, "{seen:?}");
}

fn outside_styles() -> TempDir {
    let outside = tempfile::tempdir().unwrap();
    for name in ["af_x.bin", "bf_y.bin"] {
        std::fs::write(outside.path().join(name), style_bytes(5000.0)).unwrap();
    }
    outside
}

#[test]
fn rule089_swapping_the_network_for_an_outside_link_never_loads_it() {
    let outside = fixture("constant_outside.onnx");
    load_during_swaps(&voice(), "model.onnx", &outside);
}

#[test]
fn rule089_swapping_the_vocabulary_for_an_outside_link_never_loads_it() {
    let other = voice().vocab(json!({"$": 0, "a": 3}));
    load_during_swaps(&voice(), "tokenizer.json", &other.path("tokenizer.json"));
}

#[test]
fn rule089_swapping_a_style_file_for_an_outside_link_never_loads_it() {
    let outside = outside_styles();
    let target = outside.path().join("af_x.bin");
    load_during_swaps(&voice(), "voices/af_x.bin", &target);
}

#[test]
fn rule089_swapping_the_voices_folder_for_an_outside_link_never_loads_it() {
    let outside = outside_styles();
    load_during_swaps(&voice(), "voices", outside.path());
}
