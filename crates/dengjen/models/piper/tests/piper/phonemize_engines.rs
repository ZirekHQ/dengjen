use crate::phonemize_common::*;
use serde_json::json;

#[cfg(any(feature = "hebrew", feature = "pinyin"))]
mod model_path {
    use crate::phonemize_common::{load_in, voice_dir};
    use dengjen_tts_core::DengjenError;
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};

    pub fn voice(kind: &str, key: &str, path: &str) -> Value {
        let mut config = json!({"phoneme_type": kind});
        config[key] = Value::from(path);
        config
    }

    /// The repository file or directory at `relative`, found above the tests directory.
    pub fn repo_path(relative: &str) -> PathBuf {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let tests = tests.canonicalize().expect("tests directory");
        tests
            .ancestors()
            .map(|dir| dir.join(relative))
            .find(|path| path.exists())
            .unwrap_or_else(|| panic!("missing fixture {relative}"))
    }

    pub fn load_error(dir: &Path, extra: Value) -> DengjenError {
        load_in(dir, extra).err().expect("load must fail")
    }

    pub fn assert_invalid_config(error: &DengjenError, part: &str) {
        assert!(
            matches!(error.kind(), DengjenError::InvalidConfiguration(m) if m.contains(part)),
            "{error:?}"
        );
    }

    pub fn assert_refused_paths(kind: &str, key: &str) {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let absolute = dir.path().join("inside.onnx");
        let absolute = absolute.to_str().expect("utf-8 path");
        for path in ["..", "../x", "a/../../x", "/abs/x", "", absolute] {
            let error = load_error(dir.path(), voice(kind, key, path));
            assert_invalid_config(&error, &format!("`{key}` must be a relative path inside"));
        }
    }
}

#[cfg(not(feature = "hebrew"))]
#[test]
fn rule172_hebrew_voice_loads_without_the_feature_and_fails_on_use() {
    let model = load(json!({"phoneme_type": "hebrew", "hebrew_model_path": "../x"}));
    let error = phonemize_error(&model, "שלום");
    assert_phonemization_error(&error, "requires the `hebrew` feature");
}

#[cfg(not(feature = "pinyin"))]
#[test]
fn rule172_pinyin_voice_loads_without_the_feature_and_fails_on_use() {
    let model = load(json!({"phoneme_type": "pinyin", "pinyin_model_dir": "../x"}));
    let error = phonemize_error(&model, "你好");
    assert_phonemization_error(&error, "requires the `pinyin` feature");
}

#[cfg(not(feature = "japanese"))]
#[test]
fn rule172_openjtalk_voice_loads_without_the_feature_and_fails_on_use() {
    let model = load(json!({"phoneme_type": "openjtalk"}));
    let error = phonemize_error(&model, "こんにちは");
    assert_phonemization_error(&error, "requires the `japanese` feature");
}

#[cfg(feature = "hebrew")]
pub mod hebrew {
    use super::model_path::*;
    use super::*;

    const FIXTURES: &str = "crates/text/hebrew-phonemizer/tests/fixtures";

    pub fn copy_model(to: &std::path::Path) {
        let from = repo_path(&format!("{FIXTURES}/patah.onnx"));
        std::fs::copy(from, to).expect("copy Nakdimon fixture");
    }

    #[test]
    fn rule172_hebrew_voice_without_a_model_path_fails_to_load() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let error = load_error(dir.path(), json!({"phoneme_type": "hebrew"}));
        assert_invalid_config(&error, "no Nakdimon model path was configured");
    }

    #[test]
    fn rule172_hebrew_engine_is_bound_at_load_and_outlives_the_model_file() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        copy_model(&dir.path().join("h.onnx"));
        let config = voice("hebrew", "hebrew_model_path", "./h.onnx");
        let model = load_in(dir.path(), config).expect("voice must load");
        std::fs::remove_file(dir.path().join("h.onnx")).expect("remove model");
        assert_phonemes(
            &model,
            &[
                ("שלום", &["ʃalavˈam"]),
                ("שָׁלוֹם", &["ʃˈalom"]),
                ("דרג. דג?", &["daʁagˈa dagˈa"]),
                ("abc", &[]),
                ("", &[]),
            ],
        );
    }

    #[test]
    fn rule172_missing_hebrew_model_file_fails_the_load() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let error = load_error(dir.path(), voice("hebrew", "hebrew_model_path", "gone"));
        assert!(
            matches!(error.kind(), dengjen_tts_core::DengjenError::InferenceError(m)
                if m.contains("Failed to initialize the Nakdimon inference session")),
            "{error:?}"
        );
    }

    #[test]
    fn rule089_hebrew_model_path_cannot_leave_the_voice_directory() {
        assert_refused_paths("hebrew", "hebrew_model_path");
    }

    #[cfg(unix)]
    #[test]
    fn rule089_hebrew_model_path_cannot_escape_through_a_symlink() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let outside = tempfile::tempdir().expect("temp dir");
        copy_model(&outside.path().join("h.onnx"));
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).expect("symlink");
        let config = voice("hebrew", "hebrew_model_path", "link/h.onnx");
        assert_invalid_config(&load_error(dir.path(), config), "`hebrew_model_path`");
    }
}

#[cfg(feature = "pinyin")]
pub mod pinyin {
    use super::model_path::*;
    use super::*;
    use dengjen_tts_core::DengjenError;
    use std::path::Path;

    const TOKENIZER: &str = r###"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":null,"post_processor":null,"decoder":null,"model":{"type":"WordPiece","unk_token":"[UNK]","continuing_subword_prefix":"##","max_input_chars_per_word":100,"vocab":{"[UNK]":4,"[CLS]":2,"[SEP]":3}}}"###;

    pub fn write_g2pw(dir: &Path) {
        std::fs::create_dir(dir).expect("model dir");
        for (name, body) in [
            ("MONOPHONIC_CHARS.txt", "你\tㄋㄧˇ\n好\tㄏㄠˇ\n"),
            ("POLYPHONIC_CHARS.txt", ""),
            ("char_bopomofo_dict.json", "{}"),
            (
                "bopomofo_to_pinyin_wo_tune_dict.json",
                r#"{"ㄋㄧ":"ni","ㄏㄠ":"hao"}"#,
            ),
            ("tokenizer.json", TOKENIZER),
        ] {
            std::fs::write(dir.join(name), body).expect("write model file");
        }
        let fixtures = "crates/text/pinyin-phonemizer/tests/fixtures";
        let model = repo_path(&format!("{fixtures}/ignores_mask.onnx"));
        std::fs::copy(model, dir.join("g2pw.onnx")).expect("copy g2pW fixture");
    }

    #[test]
    fn rule172_pinyin_voice_without_a_model_dir_fails_to_load() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let error = load_error(dir.path(), json!({"phoneme_type": "pinyin"}));
        assert_invalid_config(&error, "no g2pW model directory was configured");
    }

    #[test]
    fn rule172_pinyin_engine_is_bound_at_load_and_outlives_the_model_dir() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        write_g2pw(&dir.path().join("g"));
        let config = voice("pinyin", "pinyin_model_dir", "g");
        let model = load_in(dir.path(), config).expect("voice must load");
        std::fs::remove_dir_all(dir.path().join("g")).expect("remove model dir");
        assert_phonemes(
            &model,
            &[
                ("你好", &["ㄋㄧˇㄏㄠˇ"]),
                ("你好。好！", &["ㄋㄧˇㄏㄠˇ。", "ㄏㄠˇ！"]),
                ("", &[]),
            ],
        );
        assert_phonemization_error(
            &phonemize_error(&model, "abc"),
            "No Mandarin reading for 'a'",
        );
    }

    #[test]
    fn rule172_missing_pinyin_model_dir_fails_the_load() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let error = load_error(dir.path(), voice("pinyin", "pinyin_model_dir", "gone"));
        assert!(
            matches!(error.kind(), DengjenError::PhonemizationError(m)
                if m.contains("MONOPHONIC_CHARS.txt")),
            "{error:?}"
        );
    }

    #[test]
    fn rule089_pinyin_model_dir_cannot_leave_the_voice_directory() {
        assert_refused_paths("pinyin", "pinyin_model_dir");
    }

    #[cfg(unix)]
    #[test]
    fn rule089_pinyin_model_dir_cannot_escape_through_a_symlink() {
        let dir = voice_dir("synthetic_piper_batch.onnx");
        let outside = tempfile::tempdir().expect("temp dir");
        write_g2pw(&outside.path().join("g"));
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(outside.path().join("g"), link).expect("symlink");
        let config = voice("pinyin", "pinyin_model_dir", "link");
        assert_invalid_config(&load_error(dir.path(), config), "`pinyin_model_dir`");
    }
}
