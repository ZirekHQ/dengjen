//! Log filters such as `dengjen_tts_piper::inference=error` name these targets.

use crate::common::Voice;
use serde_json::json;
use tracing_test::traced_test;

fn logged_from(target: &str, part: &str) -> impl Fn(&[&str]) -> Result<(), String> {
    let target = format!(" {target}: ");
    let part = part.to_string();
    move |lines| {
        let found = lines
            .iter()
            .any(|line| line.contains(&target) && line.contains(&part));
        found
            .then_some(())
            .ok_or_else(|| format!("no line from{target}holds {part:?}: {lines:#?}"))
    }
}

#[traced_test]
#[test]
fn one_shot_errors_are_logged_from_the_inference_target() {
    let voice = Voice::one_shot("echo_basic").set("phoneme_id_map", json!({}));
    let model = voice.load();
    assert!(model.speak_one_sentence("a".to_string()).is_err());
    assert!(model.speak_batch(vec!["a".to_string()]).is_err());
    let japanese = Voice::one_shot("echo_basic").set("phoneme_type", json!("openjtalk"));
    assert!(japanese.load().phonemize_text("한").is_err());
    for span in ["speak_one_sentence{", "speak_batch{", "phonemize_text{"] {
        logs_assert(logged_from("dengjen_tts_piper::inference", span));
    }
}

#[traced_test]
#[test]
fn a_missing_embedding_mask_is_logged_from_the_inference_target() {
    Voice::one_shot("echo_embedding_dynamic").load();
    logs_assert(logged_from(
        "dengjen_tts_piper::inference",
        "without a mask",
    ));
}

#[traced_test]
#[test]
fn a_dropped_phoneme_is_logged_from_the_config_target() {
    let voice = Voice::one_shot("echo_basic").set("phoneme_type", json!("openjtalk"));
    assert!(voice.load().speak_one_sentence("ak".to_string()).is_ok());
    logs_assert(logged_from(
        "dengjen_tts_piper::config",
        "dropping a phoneme",
    ));
}
