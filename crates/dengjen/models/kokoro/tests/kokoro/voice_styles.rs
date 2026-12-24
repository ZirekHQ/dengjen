//! The style row chosen by length, and the checks on style files and voice names.

use crate::audio::{assert_error, speak};
use crate::common::{Voice, STYLE_ROWS, STYLE_WIDTH};
use dengjen_tts_core::ErrorCategory::FailedToLoadResource;
use serde_json::json;

const FILE_BYTES: usize = 522_240;

fn table(value: impl Fn(usize, usize) -> f32) -> Vec<u8> {
    (0..STYLE_ROWS * STYLE_WIDTH)
        .flat_map(|i| value(i / STYLE_WIDTH, i % STYLE_WIDTH).to_le_bytes())
        .collect()
}

#[test]
fn rule022_the_row_is_the_framed_length_minus_one_capped_at_509() {
    let model = Voice::new("echo", &["af_x"]).load();
    for (tokens, row) in [
        (0, 1.0),
        (1, 2.0),
        (10, 11.0),
        (507, 508.0),
        (508, 509.0),
        (510, 509.0),
    ] {
        let audio = speak(&model, &"a".repeat(tokens));
        assert_eq!(audio[audio.len() - 3..], [row, row, 1.0], "{tokens} tokens");
    }
}

#[test]
fn rule022_all_256_values_of_the_row_reach_the_network_in_order() {
    let voice = Voice::new("echo_style", &["af_x"]);
    let values = table(|row, column| (row * 1000 + column) as f32);
    voice.write("voices/af_x.bin", &values);
    let expected: Vec<f32> = (0..256).map(|column| (3000 + column) as f32).collect();
    assert_eq!(speak(&voice.load(), "aa"), expected);
}

#[test]
fn rule022_non_finite_style_values_pass_through() {
    let voice = Voice::new("echo_style", &["af_x"]);
    let special = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    voice.write("voices/af_x.bin", &table(|_, column| special[column % 3]));
    let audio = speak(&voice.load(), "a");
    assert_eq!(audio.len(), 256);
    assert!(audio[0].is_nan());
    assert_eq!(audio[1..3], [f32::INFINITY, f32::NEG_INFINITY]);
}

fn assert_size_refused(bytes: usize) {
    let voice = Voice::new("echo", &["af_x"]);
    voice.write("voices/af_x.bin", &vec![0; bytes]);
    let path = voice.path("voices").join("af_x.bin");
    let message = format!(
        "Kokoro voice style file `{}` is {bytes} bytes, expected 522240 (510 rows x 256 dims x 4 bytes)",
        path.display()
    );
    assert_error(&voice.load_error(), FailedToLoadResource, &message);
}

#[test]
fn rule109_a_style_file_one_byte_short_is_refused() {
    assert_size_refused(FILE_BYTES - 1);
}

#[test]
fn rule109_a_style_file_one_byte_long_is_refused() {
    assert_size_refused(FILE_BYTES + 1);
}

#[test]
fn rule109_a_style_file_one_row_short_or_long_is_refused() {
    assert_size_refused(FILE_BYTES - 1024);
    assert_size_refused(FILE_BYTES + 1024);
}

#[test]
fn rule109_an_empty_style_file_is_refused() {
    assert_size_refused(0);
}

#[test]
fn rule109_a_missing_style_file_of_a_later_voice_is_refused() {
    let voice = Voice::new("echo", &["af_x", "bf_y"]);
    std::fs::remove_file(voice.path("voices/bf_y.bin")).unwrap();
    let error = voice.load_error();
    assert_eq!(error.category(), FailedToLoadResource, "{error}");
    let path = voice.path("voices").join("bf_y.bin");
    let start = format!(
        "Failed to read Kokoro voice style file `{}`: ",
        path.display()
    );
    assert!(error.message().starts_with(&start), "{error}");
}

fn assert_name_refused(name: &str) {
    let voice = Voice::new("echo", &["af_x"]).set("voices", json!(["af_x", name]));
    let message =
        format!("Kokoro voice name `{name}` must be a plain file name without path separators");
    assert_error(&voice.load_error(), FailedToLoadResource, &message);
}

#[test]
fn rule109_a_voice_name_with_a_separator_is_refused() {
    for name in ["sub/voice", "af_x/", "./af_x"] {
        assert_name_refused(name);
    }
}

#[test]
fn rule109_a_voice_name_that_climbs_or_is_a_dot_is_refused() {
    for name in ["..", ".", "../af_x"] {
        assert_name_refused(name);
    }
}

#[test]
fn rule109_an_empty_voice_name_is_refused() {
    assert_name_refused("");
}

#[test]
fn rule109_an_absolute_voice_name_is_refused() {
    assert_name_refused("/etc/passwd");
}
