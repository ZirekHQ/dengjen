//! RULE-034, 035, 036, 217: percent mapping, appended silence, tail clean-up, mute and the
//! processor error paths. All observed through the lazy stream with a one-sentence fake model.
mod common;

use common::*;
use dengjen_tts::MAX_APPENDED_SILENCE_MS;

const NO_AUDIO: &str =
    "Sonic Error: failed to apply audio config. Invalid parameter value for rate, volume, or pitch";

fn run(input: &[f32], rate: usize, config: Option<AudioOutputConfig>) -> Vec<f32> {
    flat(&lazy(&single(input.to_vec(), rate, 1), config))
}

fn expect(input: &[f32], rate: usize, speed: f32, volume: f32, pitch: f32) -> Vec<f32> {
    sonic(
        &shaped(input, rate, 1),
        rate as u32,
        1,
        speed,
        volume,
        pitch,
    )
}

fn lazy_error(
    samples: Vec<f32>,
    rate: usize,
    ch: usize,
    config: Option<AudioOutputConfig>,
) -> DengjenError {
    let items = lazy(&single(samples, rate, ch), config);
    assert_eq!(items.len(), 1);
    items
        .into_iter()
        .next()
        .and_then(Result::err)
        .expect("an error item")
}

#[test]
fn rule034_rate_percent_maps_linearly_onto_speed_0_5_to_5_5() {
    let input = sine(16000, 16000);
    for (percent, speed) in [
        (0u8, 0.5f32),
        (10, 1.0),
        (25, 1.75),
        (50, 3.0),
        (75, 4.25),
        (100, 5.5),
    ] {
        let actual = run(&input, 16000, cfg(Some(percent), None, None, None));
        assert_close(&actual, &expect(&input, 16000, speed, 1.0, 1.0), 0.0);
    }
}

#[test]
fn rule034_rate_changes_the_output_length_by_the_speed_factor() {
    let input = sine(16000, 16000);
    let slowest = run(&input, 16000, cfg(Some(0), None, None, None)).len();
    let triple = run(&input, 16000, cfg(Some(50), None, None, None)).len();
    let fastest = run(&input, 16000, cfg(Some(100), None, None, None)).len();
    assert!(
        (28_000..36_000).contains(&slowest),
        "0% (0.5x) gave {slowest}"
    );
    assert!((4_000..6_400).contains(&triple), "50% (3.0x) gave {triple}");
    assert!(
        (2_000..4_000).contains(&fastest),
        "100% (5.5x) gave {fastest}"
    );
}

#[test]
fn rule034_rate_above_100_clamps_to_100() {
    let input = sine(16000, 16000);
    let at_100 = run(&input, 16000, cfg(Some(100), None, None, None));
    for percent in [101u8, 150, 255] {
        assert_close(
            &run(&input, 16000, cfg(Some(percent), None, None, None)),
            &at_100,
            0.0,
        );
    }
}

#[test]
fn rule034_neutral_speed_is_ten_percent_not_fifty() {
    let input = sine(16000, 16000);
    let neutral_output = run(&input, 16000, neutral());
    let ten = run(&input, 16000, cfg(Some(10), None, None, None));
    assert_close(&ten, &neutral_output, 0.0);
    assert_close(&ten, &shaped(&input, 16000, 1), 1e-4);
    let fifty = run(&input, 16000, cfg(Some(50), None, None, None));
    assert!(fifty.len() * 2 < ten.len() && fifty.len() * 4 > ten.len());
}

#[test]
fn rule034_volume_percent_scales_amplitude_linearly() {
    for (percent, gain) in [
        (1u8, 0.01f32),
        (25, 0.25),
        (50, 0.5),
        (100, 1.0),
        (150, 1.0),
        (255, 1.0),
    ] {
        let out = run(&loud(200), 1000, cfg(None, Some(percent), None, None));
        assert_eq!(out.len(), 200);
        assert_close(&out[10..100], &vec![0.5 * gain; 90], 2e-3);
    }
}

#[test]
fn rule034_volume_percent_matches_the_processor_oracle_on_a_sine() {
    let input = sine(16000, 16000);
    let actual = run(&input, 16000, cfg(None, Some(50), None, None));
    assert_close(&actual, &expect(&input, 16000, 1.0, 0.5, 1.0), 0.0);
}

#[test]
fn rule034_pitch_percent_maps_linearly_onto_0_5_to_1_5() {
    let input = sine(16000, 16000);
    for (percent, pitch) in [(0u8, 0.5f32), (25, 0.75), (50, 1.0), (75, 1.25), (100, 1.5)] {
        let actual = run(&input, 16000, cfg(None, None, Some(percent), None));
        assert_close(&actual, &expect(&input, 16000, 1.0, 1.0, pitch), 0.0);
    }
}

#[test]
fn rule034_pitch_above_100_clamps_to_100() {
    let input = sine(16000, 16000);
    let at_100 = run(&input, 16000, cfg(None, None, Some(100), None));
    assert_close(
        &run(&input, 16000, cfg(None, None, Some(200), None)),
        &at_100,
        0.0,
    );
}

#[test]
fn rule034_rate_volume_and_pitch_combine() {
    let input = sine(16000, 16000);
    let actual = run(&input, 16000, cfg(Some(40), Some(80), Some(70), None));
    assert_close(&actual, &expect(&input, 16000, 2.5, 0.8, 1.2), 0.0);
}

#[test]
fn rule217_volume_zero_outputs_zeros_of_the_neutral_length() {
    let input = sine(16000, 16000);
    let out = run(&input, 16000, cfg(None, Some(0), None, None));
    assert_eq!(out.len(), shaped(&input, 16000, 1).len());
    assert!(out.iter().all(|s| *s == 0.0));
}

#[test]
fn rule217_volume_zero_keeps_the_length_the_speed_would_give() {
    let input = sine(16000, 16000);
    let out = run(&input, 16000, cfg(Some(100), Some(0), None, None));
    assert_eq!(out.len(), expect(&input, 16000, 5.5, 1.0, 1.0).len());
    assert!(out.iter().all(|s| *s == 0.0));
}

#[test]
fn rule217_processor_output_of_nothing_is_the_no_audio_error() {
    let error = lazy_error(vec![0.25], 22050, 1, cfg(Some(100), None, None, None));
    assert!(matches!(error, DengjenError::OperationError(ref m) if m == NO_AUDIO));
}

#[test]
fn rule217_a_silence_too_short_to_survive_the_speed_up_is_the_no_audio_error() {
    let error = lazy_error(
        sine(1000, 1000),
        1000,
        1,
        cfg(Some(100), None, None, Some(1)),
    );
    assert!(matches!(error, DengjenError::OperationError(ref m) if m == NO_AUDIO));
}

#[test]
fn rule217_zero_channels_is_rejected_without_panicking() {
    let error = lazy_error(loud(10), 22050, 0, neutral());
    assert!(
        matches!(error, DengjenError::OperationError(ref m) if m == "Sonic Error: audio has zero channels")
    );
}

#[test]
fn rule217_zero_channels_without_a_config_passes_the_samples_through() {
    assert_eq!(flat(&lazy(&single(loud(10), 22050, 0), None)), loud(10));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn rule217_a_sample_rate_beyond_i32_is_rejected() {
    let error = lazy_error(loud(10), 3_000_000_000, 1, neutral());
    assert!(
        matches!(error, DengjenError::OperationError(ref m) if m == "Sonic Error: sample rate is out of range")
    );
}

fn silence_added(rate: usize, channels: usize, ms: u32) -> (usize, Vec<f32>) {
    let speech = loud(1000 * channels);
    let with = flat(&lazy(
        &single(speech.clone(), rate, channels),
        cfg(None, None, None, Some(ms)),
    ));
    let tail = with[speech.len()..].to_vec();
    (tail.len(), tail)
}

#[test]
fn rule035_silence_length_is_ms_times_rate_times_channels_over_1000_truncated() {
    let table = [
        (22050, 1, 500, 11_025),
        (22050, 2, 500, 22_050),
        (22050, 1, 1, 22),
        (1000, 1, 1, 1),
        (8000, 1, 0, 0),
        (16000, 1, 250, 4_000),
        (44100, 2, 1000, 88_200),
    ];
    for (rate, channels, ms, expected) in table {
        let (len, tail) = silence_added(rate, channels, ms);
        assert_eq!(len, expected, "{ms} ms at {rate} Hz x {channels}");
        assert!(tail.iter().all(|s| *s == 0.0));
    }
}

#[test]
fn rule035_silence_scales_with_the_rate_setting() {
    let speech = loud(1000);
    let plain = run(&speech, 22050, cfg(Some(100), None, None, None)).len();
    let both = run(&speech, 22050, cfg(Some(100), None, None, Some(500))).len();
    let oracle = sonic(&vec![0.0; 11_025], 22050, 1, 5.5, 1.0, 1.0).len();
    assert_eq!(both - plain, oracle);
    assert!(
        oracle < 2_500,
        "500 ms at 5.5x should last about 91 ms, got {oracle} samples"
    );
}

#[test]
fn rule035_silence_limit_is_60_000_ms() {
    assert_eq!(MAX_APPENDED_SILENCE_MS, 60_000);
    let at_limit = run(&loud(1000), 1000, cfg(None, None, None, Some(60_000)));
    assert_eq!(at_limit.len(), 1000 + 60_000);
}

#[test]
fn rule035_silence_above_the_limit_is_an_invalid_configuration() {
    for (ms, text) in [
        (
            60_001u32,
            "appended_silence_ms 60001 exceeds the maximum of 60000",
        ),
        (
            u32::MAX,
            "appended_silence_ms 4294967295 exceeds the maximum of 60000",
        ),
    ] {
        let error = lazy_error(loud(1000), 1000, 1, cfg(None, None, None, Some(ms)));
        assert!(
            matches!(error, DengjenError::InvalidConfiguration(ref m) if m == text),
            "{ms}"
        );
    }
}

#[test]
fn rule035_silence_above_the_sample_budget_is_an_invalid_configuration() {
    let error = lazy_error(quiet(10), 1_200_000, 1, cfg(None, None, None, Some(60_000)));
    let text = "appended silence exceeds the maximum sample budget";
    assert!(matches!(error, DengjenError::InvalidConfiguration(ref m) if m == text));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn rule035_silence_size_overflow_is_an_invalid_configuration() {
    let error = lazy_error(quiet(10), 1 << 50, 1, cfg(None, None, None, Some(60_000)));
    let text = "appended silence exceeds the maximum sample budget";
    assert!(matches!(error, DengjenError::InvalidConfiguration(ref m) if m == text));
}

#[test]
fn rule036_without_a_config_the_tail_is_trimmed_and_faded_at_5_ms() {
    let out = run(&[loud(10), vec![0.015; 3]].concat(), 1000, None);
    let expected = [
        0.5, 0.5, 0.5, 0.5, 0.5, 0.4755283, 0.4045085, 0.2938926, 0.1545085, 0.0,
    ];
    assert_close(&out, &expected, 1e-5);
}

#[test]
fn rule036_trim_threshold_is_exclusive_at_0_015() {
    let at = |tail: f32| run(&[loud(10), vec![tail; 3]].concat(), 1000, None).len();
    assert_eq!(at(0.015), 10);
    assert_eq!(at(-0.015), 10);
    assert_eq!(at(0.0150001), 13);
    assert_eq!(at(-0.0151), 13);
    assert_eq!(at(0.0), 10);
}

#[test]
fn rule036_a_quiet_pause_inside_the_sentence_is_kept() {
    let input = [loud(5), quiet(3), loud(5)].concat();
    let out = run(&input, 1000, None);
    assert_eq!(out.len(), 13);
    assert_eq!(&out[5..8], &[0.001, 0.001, 0.001]);
}

#[test]
fn rule036_fade_covers_5_ms_of_samples_at_every_rate() {
    for (rate, faded) in [
        (8000usize, 40usize),
        (16000, 80),
        (22050, 110),
        (44100, 220),
    ] {
        let out = run(&loud(1000), rate, None);
        assert_eq!(out.len(), 1000);
        assert_eq!(
            out.iter().filter(|s| **s != 0.5).count(),
            faded,
            "{rate} Hz"
        );
    }
}

#[test]
fn rule036_fade_ends_at_exactly_zero_and_rises_as_a_quarter_sine() {
    let out = run(&loud(1000), 22050, None);
    assert_eq!(out[889], 0.5);
    assert_eq!(out[999], 0.0);
    assert!((out[998] - 0.00714).abs() < 1e-4, "{}", out[998]);
    assert!((out[890] - 0.49995).abs() < 1e-4, "{}", out[890]);
}

#[test]
fn rule036_a_sentence_shorter_than_5_ms_is_faded_over_its_whole_length() {
    assert_close(&run(&loud(3), 1000, None), &[0.4330127, 0.25, 0.0], 1e-5);
    assert_eq!(run(&[0.5], 1000, None), vec![0.0]);
}

#[test]
fn rule036_stereo_trims_whole_frames_and_drops_a_trailing_partial_frame() {
    let input = [loud(20), vec![0.0, 0.02], quiet(4), vec![0.9]].concat();
    let out = run_channels(&input, 1000, 2);
    assert_eq!(out.len(), 22);
    assert_close(&out, &shaped(&input, 1000, 2), 1e-6);
    assert_eq!(&out[..12], &loud(12)[..]);
}

#[test]
fn rule036_stereo_fade_is_applied_per_sample_not_per_frame() {
    let out = run_channels(&loud(30), 1000, 2);
    assert!(
        (out[20] - 0.5 * 0.98769).abs() < 1e-4,
        "left of frame 10: {}",
        out[20]
    );
    assert!(
        (out[21] - 0.5 * 0.95106).abs() < 1e-4,
        "right of frame 10: {}",
        out[21]
    );
    assert_eq!(out[29], 0.0);
}

fn run_channels(input: &[f32], rate: usize, channels: usize) -> Vec<f32> {
    flat(&lazy(&single(input.to_vec(), rate, channels), None))
}

#[test]
fn rule036_non_finite_trailing_samples_are_trimmed_and_body_ones_are_kept() {
    let input = [
        loud(10),
        vec![f32::NAN],
        loud(10),
        vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY],
    ]
    .concat();
    let out = run(&input, 1000, None);
    assert_eq!(out.len(), 21);
    assert!(out[10].is_nan());
}

#[test]
fn rule036_a_non_finite_sample_inside_the_fade_becomes_zero() {
    let out = run(&[loud(10), vec![f32::NAN], loud(3)].concat(), 1000, None);
    assert_eq!(out.len(), 14);
    assert_eq!(out[10], 0.0);
    assert!(!out[10].is_nan());
}

#[test]
fn rule036_an_all_quiet_sentence_becomes_empty_audio_without_an_error() {
    for input in [
        quiet(500),
        vec![0.0; 500],
        vec![f32::NAN; 4],
        vec![0.015; 20],
    ] {
        let items = lazy(&single(input, 22050, 1), None);
        assert_eq!(items.len(), 1);
        assert_eq!(flat(&items), Vec::<f32>::new());
    }
}

#[test]
fn rule036_an_all_quiet_sentence_still_gets_its_appended_silence() {
    let out = run(&quiet(500), 1000, cfg(None, None, None, Some(100)));
    assert_eq!(out, vec![0.0; 100]);
}

#[test]
fn rule036_the_tail_is_trimmed_before_the_silence_is_appended() {
    let out = run(
        &[loud(10), quiet(10)].concat(),
        1000,
        cfg(None, None, None, Some(10)),
    );
    assert_eq!(out.len(), 20);
    assert!(out[10..].iter().all(|s| *s == 0.0));
}

#[test]
fn rule036_an_all_none_config_leaves_the_shaped_samples_unchanged() {
    let input = sine(16000, 16000);
    assert_close(
        &run(&input, 16000, neutral()),
        &shaped(&input, 16000, 1),
        1e-4,
    );
    assert_close(&run(&input, 16000, None), &shaped(&input, 16000, 1), 0.0);
}
