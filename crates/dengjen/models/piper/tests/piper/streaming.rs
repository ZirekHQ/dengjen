use crate::common::{assert_error, chunks, ramp, set_length_scale, speak, Model, Voice};
use dengjen_tts_core::{CancellationToken, ErrorCategory};
use serde_json::json;

/// A streaming voice whose encoder emits `frames` mel frames; sample `n` of its audio is `n`.
fn frames(frames: usize, decoder: &str) -> Model {
    let model = Voice::streaming("frames_encoder", decoder).load();
    set_length_scale(&model, frames as f32);
    model
}

/// Streams, checks the joined chunks equal the one-shot decode, and returns the chunk lengths.
fn lengths(total: usize, size: usize, padding: usize) -> Vec<usize> {
    let model = frames(total, "frames_decoder_hop4");
    let streamed = chunks(&model, "a", size, padding);
    assert_eq!(streamed.concat(), speak(&model, "a"));
    assert_eq!(streamed.concat(), ramp(0..total * 4));
    streamed.iter().map(Vec::len).collect()
}

#[test]
fn rule031_short_utterances_are_one_chunk_up_to_twice_size_plus_twice_padding() {
    assert_eq!(lengths(120, 45, 3), [480]);
    assert_eq!(lengths(130, 45, 3), [520]);
    assert_eq!(lengths(131, 45, 3), [180, 344]);
}

#[test]
fn rule032_chunks_grow_and_tile_the_one_shot_audio() {
    assert_eq!(lengths(500, 45, 20), [180, 440, 620, 760]);
}

#[test]
fn rule032_a_tail_of_44_frames_or_fewer_joins_the_previous_chunk() {
    assert_eq!(lengths(219, 45, 20), [180, 696]);
    assert_eq!(lengths(220, 45, 20), [180, 440, 260]);
}

#[test]
fn rule032_chunk_width_is_capped_at_1024_frames() {
    let expected = [2000, 4080, 4176, 4176, 1568];
    assert_eq!(lengths(4000, 500, 20), expected);
}

#[test]
fn rule115_padding_is_raised_to_20_and_size_to_the_padding() {
    assert_eq!(lengths(500, 45, 3), lengths(500, 45, 20));
    assert_eq!(lengths(500, 0, 0), lengths(500, 20, 20));
    assert_eq!(lengths(500, 10, 30), lengths(500, 30, 30));
    assert_eq!(lengths(500, 20, 20)[0], 80);
}

#[test]
fn rule031_hop_length_defaults_to_256_samples_per_frame() {
    let mut voice = Voice::streaming("frames_encoder", "frames_decoder_hop256");
    voice.config.as_object_mut().unwrap().remove("hop_length");
    let model = voice.load();
    set_length_scale(&model, 200.0);
    let streamed = chunks(&model, "a", 45, 20);
    assert_eq!(
        streamed.iter().map(Vec::len).collect::<Vec<_>>(),
        [11520, 39680]
    );
    assert_eq!(streamed.concat(), ramp(0..51200));
}

#[test]
fn rule116_the_speaker_output_g_is_passed_to_the_decoder() {
    let model = Voice::streaming("frames_encoder_g", "frames_decoder_g")
        .set("default_speaker_id", json!(2))
        .load();
    set_length_scale(&model, 200.0);
    let expected = ramp(200_000..200_800);
    assert_eq!(speak(&model, "a"), expected);
    assert_eq!(chunks(&model, "a", 45, 20).concat(), expected);
}

#[test]
fn rule002_the_encoder_receives_the_same_inputs_as_a_one_shot_model() {
    let mut voice = Voice::streaming("echo_encoder", "frames_decoder_hop1");
    voice.config["hop_length"] = json!(1);
    let model = voice.load();
    let expected = [7.0, 1.0, 3.0, 4.0, 3.0, 5.0, 3.0, 2.0, 0.5, 2.0, 0.25];
    assert_eq!(speak(&model, "ab"), expected);
    assert_eq!(chunks(&model, "ab", 45, 20).concat(), expected);
}

fn stream_error(model: &Model) -> dengjen_tts_core::DengjenError {
    let token = CancellationToken::new();
    match model.stream_synthesis("a".into(), 45, 20, token) {
        Ok(_) => panic!("the stream started"),
        Err(error) => error,
    }
}

#[test]
fn rule116_a_missing_encoder_output_fails_synthesis() {
    for (encoder, name) in [("encoder_no_z", "z"), ("encoder_no_y_mask", "y_mask")] {
        let model = Voice::streaming(encoder, "frames_decoder_hop4").load();
        let part = format!("Encoder output `{name}` is missing");
        assert_error(&stream_error(&model), ErrorCategory::Inference, &part);
        let error = model.speak_one_sentence("a".into()).err().unwrap();
        assert_error(&error, ErrorCategory::Inference, &part);
    }
}

#[test]
fn rule116_an_encoder_output_with_two_dimensions_fails_synthesis() {
    let cases = [("encoder_z_rank2", "z"), ("encoder_y_mask_rank2", "y_mask")];
    for (encoder, name) in cases {
        let model = Voice::streaming(encoder, "frames_decoder_hop4").load();
        set_length_scale(&model, 5.0);
        let part = format!("`{name}` must have at least 3 dimensions");
        assert_error(&stream_error(&model), ErrorCategory::Operation, &part);
    }
}

/// The fixture decoder fails on the chunk whose slice starts at frame 25.
#[test]
fn rule032_a_failed_chunk_yields_an_error_and_its_audio_is_skipped() {
    let model = frames(500, "frames_decoder_fails_at_25");
    let results: Vec<_> = model
        .stream_synthesis("a".into(), 45, 20, CancellationToken::new())
        .unwrap()
        .map(|chunk| chunk.map(|samples| samples.into_vec()))
        .collect();
    assert_eq!(results.len(), 4);
    assert_eq!(results[0].as_ref().unwrap(), &ramp(0..180));
    let error = results[1].as_ref().err().unwrap();
    assert_eq!(error.category(), ErrorCategory::Inference);
    assert_eq!(results[2].as_ref().unwrap(), &ramp(620..1240));
    assert_eq!(results[3].as_ref().unwrap(), &ramp(1240..2000));
}

#[test]
fn rule115_a_one_shot_voice_cannot_stream() {
    let model = Voice::one_shot("echo_basic").load();
    let part = "Streaming synthesis is not supported";
    assert_error(
        &stream_error(&model),
        ErrorCategory::UnsupportedOperation,
        part,
    );
}

#[test]
fn rule031_a_request_cancelled_before_it_starts_yields_nothing_and_no_error() {
    let model = Voice::streaming("encoder_no_z", "frames_decoder_hop4").load();
    let token = CancellationToken::new();
    token.cancel();
    let stream = model.stream_synthesis("a".into(), 45, 20, token).unwrap();
    assert_eq!(stream.count(), 0);
}

#[test]
fn rule032_cancelling_mid_stream_ends_it_silently() {
    let model = frames(500, "frames_decoder_hop4");
    let token = CancellationToken::new();
    let mut stream = model
        .stream_synthesis("a".into(), 45, 20, token.clone())
        .unwrap();
    assert_eq!(stream.next().unwrap().unwrap().into_vec(), ramp(0..180));
    token.cancel();
    assert!(stream.next().is_none());
}
