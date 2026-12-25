//! Log filters such as `dengjen_tts_melotts=error` name this target.

use crate::common::{load_error, Model, Voice};
use serde_json::json;
use tracing_test::traced_test;

/// Exactly one ERROR line, holding every one of `parts` and the crate target.
fn one_error(parts: &[&str]) -> impl Fn(&[&str]) -> Result<(), String> {
    let mut parts: Vec<String> = parts.iter().map(|p| p.to_string()).collect();
    parts.push(" dengjen_tts_melotts: error=".to_string());
    move |lines| {
        let errors: Vec<_> = lines
            .iter()
            .filter(|l| l.contains(" ERROR ") && l.contains(" dengjen_tts_melotts"))
            .collect();
        let found = errors.len() == 1 && parts.iter().all(|p| errors[0].contains(p));
        found
            .then_some(())
            .ok_or_else(|| format!("wanted {parts:?}: {errors:#?}"))
    }
}

fn failing_model() -> Model {
    Voice::new("fails_on_high_ids")
        .set("phone_id_map", json!({"a": [4], "z": [10]}))
        .load()
}

#[traced_test]
#[test]
fn load_errors_are_logged_from_the_crate_target() {
    load_error("/nonexistent/config.json".as_ref());
    logs_assert(one_error(&[
        "from_config_path{config_path=/nonexistent/config.json}",
    ]));
}

#[traced_test]
#[test]
fn phonemize_errors_are_logged_once() {
    let phonemizer = json!({"type": "espeak", "voice": "not-a-real-language-code"});
    let model = Voice::new("echo").set("phonemizer", phonemizer).load();
    assert!(model.phonemize_text("hello").is_err());
    logs_assert(one_error(&["phonemize_text{text_len=5}"]));
}

#[traced_test]
#[test]
fn sentence_errors_are_logged_once() {
    assert!(failing_model()
        .speak_one_sentence("zz".to_string())
        .is_err());
    logs_assert(one_error(&["speak_one_sentence{phonemes_len=2}"]));
}

#[traced_test]
#[test]
fn a_failing_batch_logs_only_its_first_failing_sentence_once() {
    let batch = ["a", "zz", "zzzz"].map(String::from).to_vec();
    assert!(failing_model().speak_batch(batch).is_err());
    logs_assert(one_error(&[
        "speak_batch{batch_len=3}",
        "speak_one_sentence{phonemes_len=2}",
    ]));
}
