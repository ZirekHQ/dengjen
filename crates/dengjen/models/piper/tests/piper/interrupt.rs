use crate::common::{set_length_scale, speak, Voice};
use dengjen_tts_core::ErrorCategory;
use std::time::{Duration, Instant};

#[test]
fn rule170_interrupt_is_false_when_nothing_runs() {
    let model = Voice::one_shot("slow_loop").load();
    assert!(!model.interrupt());
    assert_eq!(speak(&model, "a"), [2.0]);
    assert!(!model.interrupt());
}

#[test]
fn rule170_interrupt_fails_the_running_sentence_and_the_next_one_runs() {
    let model = Voice::one_shot("slow_loop").load();
    set_length_scale(&model, 3_000_000.0);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| model.speak_one_sentence("a".into()));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !model.interrupt() && !running.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        let error = running.join().unwrap().expect_err("interrupted run");
        assert_eq!(error.category(), ErrorCategory::Inference, "{error}");
    });
    set_length_scale(&model, 5.0);
    assert_eq!(speak(&model, "a"), [5.0]);
}

#[test]
fn rule170_a_streaming_voice_cannot_be_interrupted() {
    let model = Voice::streaming("frames_encoder", "frames_decoder_hop4").load();
    assert!(!model.interrupt());
}
