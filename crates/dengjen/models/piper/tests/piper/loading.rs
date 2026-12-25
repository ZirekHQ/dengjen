use crate::common::{self, assert_error, fixture, speak, Voice};
use dengjen_tts_core::ErrorCategory;
use dengjen_tts_piper::VitsModel;
use serde_json::json;

fn refused(model: &str, part: &str) {
    let error = Voice::one_shot(model).load_error();
    assert_error(&error, ErrorCategory::InvalidConfiguration, part);
}

fn multi_speaker(model: &str) -> Voice {
    Voice::one_shot(model)
        .set("num_speakers", json!(2))
        .set("speaker_id_map", json!({"x": 0, "y": 1}))
}

const AB: [f32; 11] = [7.0, 1.0, 3.0, 4.0, 3.0, 5.0, 3.0, 2.0, 0.5, 2.0, 0.25];

#[test]
fn rule171_one_shot_loads_the_file_named_after_the_config() {
    let voice = Voice::empty();
    voice.copy("constant_inside", "voice.onnx");
    voice.copy("constant_outside", "other.onnx");
    assert_eq!(speak(&voice.load(), "a"), [0.25; 4]);
}

#[test]
fn rule171_vits_model_new_takes_the_network_path_explicitly() {
    let voice = Voice::empty();
    let network = fixture("constant_outside.onnx");
    let model = VitsModel::new(voice.config_path(), &network).unwrap();
    let model: common::Model = std::sync::Arc::new(model);
    assert_eq!(speak(&model, "a"), [0.75; 4]);
    assert!(!model.supports_streaming_output());
}

#[test]
fn rule171_streaming_loads_encoder_and_decoder_not_the_named_file() {
    let voice = Voice::streaming("frames_encoder", "frames_decoder_hop4");
    assert!(voice.load().supports_streaming_output());
    std::fs::remove_file(voice.dir.path().join("decoder.onnx")).unwrap();
    let part = "Failed to initialize onnxruntime";
    assert_error(&voice.load_error(), ErrorCategory::Inference, part);
}

#[test]
fn rule171_streaming_false_ignores_encoder_and_decoder() {
    let voice =
        Voice::streaming("frames_encoder", "frames_decoder_hop4").set("streaming", json!(false));
    assert_eq!(voice.load_error().category(), ErrorCategory::Inference);
}

#[test]
fn rule171_a_missing_model_file_is_an_inference_error() {
    let error = Voice::empty().load_error();
    assert_eq!(error.category(), ErrorCategory::Inference);
}

#[test]
fn rule171_a_missing_encoder_is_an_inference_error() {
    let voice = Voice::streaming("frames_encoder", "frames_decoder_hop4");
    std::fs::remove_file(voice.dir.path().join("encoder.onnx")).unwrap();
    assert_eq!(voice.load_error().category(), ErrorCategory::Inference);
}

#[test]
fn rule171_a_corrupt_model_file_is_an_inference_error() {
    for streaming in [false, true] {
        let voice = Voice::empty().set("streaming", json!(streaming));
        for name in ["voice.onnx", "encoder.onnx", "decoder.onnx"] {
            std::fs::write(voice.dir.path().join(name), b"not a model").unwrap();
        }
        assert_eq!(voice.load_error().category(), ErrorCategory::Inference);
    }
}

#[test]
fn a_model_in_the_ort_format_is_refused() {
    let voice = Voice::empty();
    let header = b"\x18\0\0\0ORTM\0\0\0\0";
    std::fs::write(voice.dir.path().join("voice.onnx"), header).unwrap();
    let part = "export it as an ONNX file";
    assert_error(&voice.load_error(), ErrorCategory::Inference, part);
}

#[cfg(unix)]
#[test]
fn rule089_symlinks_to_files_inside_the_voice_folder_load() {
    let voice = Voice::empty();
    std::fs::create_dir(voice.dir.path().join("blobs")).unwrap();
    voice.copy("constant_inside", "blobs/network");
    std::os::unix::fs::symlink("blobs/network", voice.dir.path().join("voice.onnx")).unwrap();
    assert_eq!(speak(&voice.load(), "a"), [0.25; 4]);
}

#[test]
fn rule110_three_unfamiliar_inputs_are_read_by_position() {
    let model = Voice::one_shot("positional3").load();
    assert_eq!(speak(&model, "ab"), AB);
}

#[test]
fn rule110_four_unfamiliar_inputs_serve_a_multi_speaker_voice() {
    let model = multi_speaker("positional4").load();
    assert_eq!(speak(&model, "ab"), [&AB[..], &[0.0]].concat());
}

#[test]
fn rule110_input_count_must_fit_the_speaker_count() {
    let error = multi_speaker("positional3").load_error();
    let part = "requires a 4-input";
    assert_error(&error, ErrorCategory::InvalidConfiguration, part);
    refused("positional4", "signature of length 4");
    refused("bad_positional_five", "signature of length 5");
}

#[test]
fn rule110_the_fourth_input_type_is_checked() {
    let error = multi_speaker("bad_positional_speaker").load_error();
    let part = "`x3` input must be a tensor of type int64[B]";
    assert_error(&error, ErrorCategory::InvalidConfiguration, part);
}

#[test]
fn rule110_types_of_the_first_three_inputs_are_not_checked_at_load() {
    for name in ["positional_float_lengths", "positional_int32_ids"] {
        let model = Voice::one_shot(name).load();
        let error = model.speak_one_sentence("ab".into()).err().unwrap();
        let part = "Failed to run model inference";
        assert_error(&error, ErrorCategory::Inference, part);
    }
}

#[test]
fn rule110_a_newer_name_among_unfamiliar_ones_is_ambiguous() {
    refused(
        "bad_positional_with_lid",
        "Ambiguous VITS ONNX input signature",
    );
}

#[test]
fn rule110_a_misplaced_standard_name_is_accepted_only_if_types_fit_positions() {
    let model = Voice::one_shot("positional_misplaced_matching").load();
    assert_eq!(speak(&model, "ab"), AB);
    refused(
        "bad_positional_misplaced",
        "Ambiguous VITS ONNX input signature",
    );
}

#[test]
fn rule111_named_core_inputs_are_required_and_typed() {
    refused("bad_missing_scales", "`scales` exactly once, found 0");
    refused(
        "bad_ids_type",
        "`input` input must be a tensor of type int64[B, T]",
    );
    refused(
        "bad_ids_rank",
        "`input` input must be a tensor of type int64[B, T]",
    );
    refused(
        "bad_lengths_batch",
        "`input_lengths` input must be a tensor of type int64[B]",
    );
    refused(
        "bad_scales_size",
        "`scales` input must be a tensor of type float32[3]",
    );
    refused(
        "bad_sid_type",
        "`sid` input must be a tensor of type int64[B]",
    );
}

#[test]
fn rule111_optional_inputs_are_typed_and_not_duplicated() {
    refused("bad_prosody_width", "must have shape [1, T, 3]");
    refused("bad_prosody_type", "must have element type int64");
    refused("bad_embedding_rank", "rank-2 shape [1, D]");
    refused("bad_embedding_type", "must be a float32 tensor");
    refused("bad_embedding_wide", "dimension `16385`");
    refused(
        "bad_embedding_twice",
        "duplicate optional input `speaker_embedding`",
    );
    refused("bad_mask_shape", "int64[1, 1]");
}

#[test]
fn rule111_a_multi_speaker_voice_needs_a_sid_input() {
    let error = multi_speaker("echo_basic").load_error();
    let part = "requires a `sid` speaker input";
    assert_error(&error, ErrorCategory::InvalidConfiguration, part);
}

#[test]
fn rule111_the_streaming_encoder_is_validated_the_same_way() {
    let voice = Voice::streaming("bad_missing_scales", "frames_decoder_hop4");
    let part = "`scales` exactly once";
    assert_error(
        &voice.load_error(),
        ErrorCategory::InvalidConfiguration,
        part,
    );
}

#[test]
fn rule111_a_network_without_inputs_is_rejected() {
    refused("bad_no_inputs", "reports no inputs");
}

#[test]
fn rule171_both_public_model_types_are_send_and_sync() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<VitsModel>();
    send_sync::<dengjen_tts_piper::VitsStreamingModel>();
}
