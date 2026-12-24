//! Log filters such as `dengjen_tts_kokoro::inference=error` name these targets.

use crate::common::{Model, Voice};
use dengjen_tts_core::CancellationToken;
use serde_json::json;
use tracing_test::traced_test;

fn logged(span: &str, target: &str) -> impl Fn(&[&str]) -> Result<(), String> {
    let parts = [span.to_string(), format!(" {target}: error=")];
    move |lines| {
        let found = lines
            .iter()
            .any(|line| parts.iter().all(|part| line.contains(part)));
        found
            .then_some(())
            .ok_or_else(|| format!("no line holds {parts:?}: {lines:#?}"))
    }
}

fn failing_model() -> Model {
    Voice::new("fails_on_high_ids", &["qq_x"])
        .vocab(json!({"$": 0, "z": 10}))
        .load()
}

const INFERENCE: &str = "dengjen_tts_kokoro::inference";

#[traced_test]
#[test]
fn rule109_load_errors_are_logged_from_the_crate_target() {
    let error = Voice::new("echo", &[]).load_error();
    assert_eq!(error.message(), "No voices in config");
    logs_assert(logged(
        "from_config_path{config_path=",
        "dengjen_tts_kokoro",
    ));
}

#[traced_test]
#[test]
fn rule169_phonemize_errors_are_logged_from_the_inference_target() {
    assert!(failing_model().phonemize_text("hello").is_err());
    logs_assert(logged("phonemize_text{text_len=5}", INFERENCE));
}

#[traced_test]
#[test]
fn rule019_batch_errors_are_logged_from_the_inference_target() {
    assert!(failing_model().speak_batch(vec!["z".to_string()]).is_err());
    logs_assert(logged("speak_batch{batch_len=1}", INFERENCE));
}

#[traced_test]
#[test]
fn rule019_sentence_errors_are_logged_from_the_inference_target() {
    assert!(failing_model()
        .speak_one_sentence("zz".to_string())
        .is_err());
    logs_assert(logged("speak_one_sentence{phonemes_len=2}", INFERENCE));
}

#[traced_test]
#[test]
fn rule079_stream_errors_are_logged_from_the_inference_target() {
    let model = failing_model();
    let token = CancellationToken::new();
    assert!(model
        .stream_synthesis("z".to_string(), 7, 3, token)
        .is_err());
    let span = "stream_synthesis{_chunk_padding=3 phonemes_len=1}";
    logs_assert(logged(span, INFERENCE));
}
