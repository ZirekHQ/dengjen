use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use dengjen_speechd::engine::{start_runtime, Engine};
use dengjen_speechd::{run, Backend, Settings, VoiceInfo};

fn ready() -> Result<(), String> {
    Ok(())
}

fn broken() -> Result<(), String> {
    Err("no onnx runtime".to_owned())
}

/// ONNX Runtime starts once per process, and several tests here need it.
fn shared_runtime() -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED.get_or_init(start_runtime).clone()
}

fn install(voices_dir: &Path, key: &str) {
    let dir = voices_dir.join("piper").join(key);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{key}.onnx.json")), "{}").unwrap();
}

const REAL_VOICE: &str = "ku_TR-berfin_renas-medium";
const BROKEN_VOICE: &str = "zz_ZZ-broken-low";

/// A private copy of the real voice, or `None` when no voices directory is configured.
fn copy_of_the_real_voice() -> Option<tempfile::TempDir> {
    let Some(source) = std::env::var_os("DENGJEN_SPEECHD_TEST_VOICES_DIR").map(PathBuf::from)
    else {
        println!("skipped: DENGJEN_SPEECHD_TEST_VOICES_DIR is not set");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), REAL_VOICE);
    for extension in ["onnx", "onnx.json"] {
        let file = format!("piper/{REAL_VOICE}/{REAL_VOICE}.{extension}");
        std::fs::copy(source.join(&file), dir.path().join(&file)).unwrap();
    }
    Some(dir)
}

fn speak_with(engine: &mut Engine, voice: &str) -> Result<Vec<i16>, String> {
    let settings = Settings {
        synthesis_voice: Some(voice.to_owned()),
        ..Settings::default()
    };
    let chunks = engine.synthesize("Silav", &settings)?;
    let audio = chunks.collect::<Result<Vec<_>, _>>()?;
    Ok(audio.into_iter().flat_map(|chunk| chunk.samples).collect())
}

fn is_sound(samples: &[i16]) -> bool {
    samples.iter().any(|sample| *sample != 0)
}

fn refusal(engine: &mut Engine) -> String {
    match engine.synthesize("Silav", &Settings::default()) {
        Ok(_) => panic!("synthesis must be refused"),
        Err(error) => error,
    }
}

#[test]
fn rule198_a_runtime_that_cannot_start_fails_init() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::new(dir.path().to_owned(), broken);
    assert_eq!(engine.init(), Err("no onnx runtime".to_owned()));
}

#[test]
fn rule198_rule229_a_runtime_failure_replies_399() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_TR-x");
    let mut output = Vec::new();
    run(
        Engine::new(dir.path().to_owned(), broken),
        Cursor::new(b"INIT\nSPEAK\nSilav\n.\n".to_vec()),
        &mut output,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "399-no onnx runtime\n399 ERR CANT INIT MODULE\n"
    );
}

#[test]
fn rule229_the_runtime_starts_once_during_init() {
    static STARTS: AtomicUsize = AtomicUsize::new(0);
    fn counted() -> Result<(), String> {
        STARTS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_TR-x");
    let mut engine = Engine::new(dir.path().to_owned(), counted);
    assert_eq!(STARTS.load(Ordering::SeqCst), 0);
    engine.init().unwrap();
    assert_eq!(STARTS.load(Ordering::SeqCst), 1);
    refusal(&mut engine);
    refusal(&mut engine);
    assert_eq!(STARTS.load(Ordering::SeqCst), 1);
}

#[test]
fn rule198_init_without_voices_succeeds_and_says_how_to_add_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::new(dir.path().to_owned(), ready);
    let hint = format!(
        "no voices installed in {}; install one with `dengjen voices install ku_TR-berfin_renas-medium`",
        dir.path().display()
    );
    assert_eq!(engine.init(), Ok(format!("dengjen: {hint}")));
    assert!(engine.voices().is_empty());
    assert_eq!(refusal(&mut engine), hint);
}

#[test]
fn rule229_init_counts_the_voices_and_lists_them() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_TR-x");
    install(dir.path(), "en_GB-y");
    let mut engine = Engine::new(dir.path().to_owned(), ready);
    let expected = format!("dengjen: 2 voice(s) in {}", dir.path().display());
    assert_eq!(engine.init(), Ok(expected));
    let voice = |name: &str, language: &str| VoiceInfo {
        name: name.to_owned(),
        language: language.to_owned(),
        variant: "none".to_owned(),
    };
    assert_eq!(
        engine.voices(),
        [voice("en_GB-y", "en-GB"), voice("ku_TR-x", "ku-TR")]
    );
}

#[test]
fn rule229_a_voice_that_fails_to_load_keeps_the_loaded_voice() {
    let Some(dir) = copy_of_the_real_voice() else {
        return;
    };
    install(dir.path(), BROKEN_VOICE);
    let mut engine = Engine::new(dir.path().to_owned(), shared_runtime);
    engine.init().unwrap();
    assert!(is_sound(&speak_with(&mut engine, REAL_VOICE).unwrap()));

    assert!(speak_with(&mut engine, BROKEN_VOICE).is_err());
    let model = format!("piper/{REAL_VOICE}/{REAL_VOICE}.onnx");
    std::fs::remove_file(dir.path().join(model)).unwrap();

    let mut fresh = Engine::new(dir.path().to_owned(), ready);
    assert!(speak_with(&mut fresh, REAL_VOICE).is_err());
    assert!(is_sound(&speak_with(&mut engine, REAL_VOICE).unwrap()));
}

#[cfg(unix)]
#[test]
fn a_voice_whose_network_links_out_of_its_folder_is_not_loaded() {
    const LINKED_VOICE: &str = "zz_ZZ-linked-low";
    let Some(dir) = copy_of_the_real_voice() else {
        return;
    };
    let file =
        |key: &str, extension: &str| dir.path().join(format!("piper/{key}/{key}.{extension}"));
    install(dir.path(), LINKED_VOICE);
    std::fs::copy(
        file(REAL_VOICE, "onnx.json"),
        file(LINKED_VOICE, "onnx.json"),
    )
    .unwrap();
    std::os::unix::fs::symlink(file(REAL_VOICE, "onnx"), file(LINKED_VOICE, "onnx")).unwrap();
    let mut engine = Engine::new(dir.path().to_owned(), shared_runtime);
    engine.init().unwrap();

    let error = speak_with(&mut engine, LINKED_VOICE).unwrap_err();

    assert!(
        error.contains("must be a file inside the voice directory"),
        "{error}"
    );
    assert!(is_sound(&speak_with(&mut engine, REAL_VOICE).unwrap()));
}
