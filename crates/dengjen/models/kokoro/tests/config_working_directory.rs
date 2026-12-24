//! A binary of its own, because the test changes the working directory of the process.

use std::path::Path;

const STYLE_FILE_BYTES: usize = 510 * 256 * 4;
const CONFIG: &str = r#"{
    "model_type": "kokoro",
    "model_path": "model.onnx",
    "voices_dir": "voices",
    "vocab_path": "tokenizer.json",
    "sample_rate": 24000,
    "voices": ["af_x"]
}"#;

fn write_voice(folder: &Path) {
    let network = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/echo.onnx");
    let vocab = r#"{"model": {"vocab": {"$": 0, "a": 2}}}"#;
    std::fs::copy(network, folder.join("model.onnx")).unwrap();
    std::fs::create_dir(folder.join("voices")).unwrap();
    std::fs::write(folder.join("voices/af_x.bin"), [0; STYLE_FILE_BYTES]).unwrap();
    std::fs::write(folder.join("tokenizer.json"), vocab).unwrap();
    std::fs::write(folder.join("config.json"), CONFIG).unwrap();
}

#[test]
fn rule109_a_config_path_without_a_parent_resolves_in_the_working_directory() {
    let folder = tempfile::tempdir().unwrap();
    write_voice(folder.path());
    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(folder.path()).unwrap();
    let result = dengjen_tts_kokoro::from_config_path(Path::new("config.json"));
    std::env::set_current_dir(before).unwrap();
    let audio = result.unwrap().speak_one_sentence("a".to_string()).unwrap();
    assert_eq!(audio.samples.into_vec().len(), 6);
}
