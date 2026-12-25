//! Missing symbols are warned about, and the voice's files stay inside the voice folder.
#![cfg(unix)]

use crate::audio::{assert_error, echoed, echoed_a, speak, SCALES};
use crate::common::{fixture, Voice};
use dengjen_tts_core::{DengjenError, ErrorCategory};
use serde_json::{json, Value};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tracing_test::traced_test;

fn warnings(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| l.contains(" WARN ") && l.contains(" dengjen_tts_melotts"))
        .map(|l| l.to_string())
        .collect()
}

/// One warning that names every symbol of `missing` and no other reserved symbol.
fn one_warning(missing: &'static [&str]) -> impl Fn(&[&str]) -> Result<(), String> {
    move |lines| {
        let found = warnings(lines);
        let names = |symbol: &&str| found[0].contains(&format!("`{symbol}`"));
        let right = found.len() == 1
            && ["^", "$", "_"]
                .iter()
                .all(|s| names(s) == missing.contains(s));
        right
            .then_some(())
            .ok_or_else(|| format!("wanted {missing:?}: {found:#?}"))
    }
}

/// Loads and speaks, and checks that id 0 is used for each missing symbol.
fn speak_with(phones: Value, ids: [i64; 4]) {
    let model = Voice::new("echo").set("phone_id_map", phones).load();
    for _ in 0..2 {
        assert_eq!(speak(&model, "a"), echoed(&ids, &[20; 4], 0, SCALES));
    }
}

#[traced_test]
#[test]
fn rule112_all_missing_symbols_are_named_in_one_warning() {
    speak_with(json!({"a": [4]}), [0, 4, 0, 0]);
    logs_assert(one_warning(&["^", "$", "_"]));
}

#[traced_test]
#[test]
fn rule112_one_missing_start_symbol_is_warned_about() {
    speak_with(json!({"a": [4], "$": [2], "_": [3]}), [0, 4, 3, 2]);
    logs_assert(one_warning(&["^"]));
}

#[traced_test]
#[test]
fn rule112_symbols_with_no_id_count_as_missing() {
    speak_with(json!({"a": [4], "^": [1], "$": [], "_": []}), [1, 4, 0, 0]);
    logs_assert(one_warning(&["$", "_"]));
}

#[traced_test]
#[test]
fn rule112_a_complete_table_logs_no_warning() {
    speak_with(
        json!({"a": [4], "^": [1], "$": [2], "_": [3]}),
        [1, 4, 3, 2],
    );
    logs_assert(|lines: &[&str]| match warnings(lines) {
        found if found.is_empty() => Ok(()),
        found => Err(format!("{found:#?}")),
    });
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

#[test]
fn rule089_a_network_link_leaving_the_voice_folder_is_refused() {
    let (voice, outside) = (Voice::new("echo"), tempfile::tempdir().unwrap());
    let target = outside.path().join("target");
    relink(&voice, "model.onnx", &target, &target);
    let message = "`model_path` must be a relative path inside the voice directory, \
                   also after following symlinks, got `model.onnx`";
    let error = voice.load_error();
    assert_error(&error, ErrorCategory::InvalidConfiguration, message);
}

#[test]
fn rule089_a_model_dir_link_leaving_the_voice_folder_is_refused() {
    let phonemizer = json!({"type": "pinyin", "model_dir": "g2pw"});
    let voice = Voice::new("echo").set("phonemizer", phonemizer);
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), voice.path("g2pw")).unwrap();
    let message = "`phonemizer.model_dir` must be a relative path inside the voice directory, \
                   also after following symlinks, got `g2pw`";
    let error = voice.load_error();
    assert_error(&error, ErrorCategory::InvalidConfiguration, message);
}

#[test]
fn rule089_a_lexical_escape_has_the_new_error_text() {
    let voice = Voice::new("echo").set("model_path", json!("../x.onnx"));
    let message = "`model_path` must be a relative path inside the voice directory, \
                   also after following symlinks, got `../x.onnx`";
    let error = voice.load_error();
    assert_error(&error, ErrorCategory::InvalidConfiguration, message);
}

#[test]
fn rule089_a_link_that_leaves_the_folder_and_comes_back_is_refused() {
    let voice = Voice::new("echo");
    let name = voice.dir.path().file_name().unwrap();
    let link = Path::new("..").join(name).join("target");
    relink(&voice, "model.onnx", &voice.path("target"), &link);
    assert_refused(&voice, ErrorCategory::InvalidConfiguration);
}

#[test]
fn rule089_links_that_stay_inside_the_voice_folder_load() {
    let voice = Voice::new("echo");
    let kept = voice.path("kept");
    relink(&voice, "model.onnx", &kept, Path::new("kept"));
    assert_eq!(speak(&voice.load(), "a"), echoed_a(0, SCALES));
}

#[test]
fn rule089_a_network_with_weights_in_a_separate_file_is_refused() {
    let voice = Voice::new("external_data");
    let weights = "external_weights.data";
    std::fs::copy(fixture(weights), voice.path(weights)).unwrap();
    assert_refused(&voice, ErrorCategory::FailedToLoadResource);
}

fn load_within_limit(config: PathBuf) -> Option<DengjenError> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let error = dengjen_tts_melotts::from_config_path(&config).err();
        sender.send(error)
    });
    receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("loading hangs")
}

fn assert_replacement_refused(create: fn(&Path)) {
    let voice = Voice::new("echo");
    std::fs::remove_file(voice.path("model.onnx")).unwrap();
    create(&voice.path("model.onnx"));
    let error = load_within_limit(voice.config_path()).expect("the voice must not load");
    let category = ErrorCategory::FailedToLoadResource;
    assert_eq!(error.category(), category, "{error}");
}

#[test]
fn a_network_path_that_is_a_directory_is_refused() {
    assert_replacement_refused(|path| std::fs::create_dir(path).unwrap());
}

#[test]
fn a_network_path_that_is_a_fifo_is_refused_without_hanging() {
    assert_replacement_refused(|path| {
        let status = std::process::Command::new("mkfifo").arg(path).status();
        assert!(status.unwrap().success());
    });
}

#[derive(Default, Debug)]
struct Outcomes {
    inside: usize,
    outside: usize,
    refused: usize,
    other: usize,
}

fn load_once(config: &Path, seen: &mut Outcomes) {
    match dengjen_tts_melotts::from_config_path(config) {
        Ok(model) if speak(&model, "a") == echoed_a(0, SCALES) => seen.inside += 1,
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
        let _stop = StopOnDrop(&stop);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            load_once(config, &mut seen);
        }
    });
    seen
}

#[test]
fn rule089_swapping_the_network_for_an_outside_link_never_loads_it() {
    let voice = Voice::new("echo");
    let link = voice.path("model.onnx");
    let inside = Path::new("inside");
    relink(&voice, "model.onnx", &voice.path("inside"), inside);
    let outside = fixture("constant_outside.onnx");
    let seen = race(&voice.config_path(), &link, inside, &outside);
    assert_eq!((seen.outside, seen.other), (0, 0), "{seen:?}");
    assert!(seen.inside > 0 && seen.refused > 0, "{seen:?}");
}
