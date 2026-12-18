use dengjen_audio_ops::{AudioOpsError, AudioSamples};
use std::f32::consts::PI;
use std::ops::Range;

const INF: f32 = f32::INFINITY;
const NINF: f32 = f32::NEG_INFINITY;
const NAN: f32 = f32::NAN;

fn samples(values: &[f32]) -> AudioSamples {
    AudioSamples::from(values.to_vec())
}

fn i16s(values: &[f32]) -> Vec<i16> {
    samples(values).to_i16_vec()
}

fn gain(i: usize, span: usize) -> f32 {
    (i as f32 / span as f32 * PI / 2.0).sin()
}

fn assert_values(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} != {expected:?}");
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            a == e || (a.is_nan() && e.is_nan()),
            "{actual:?} != {expected:?}"
        );
    }
}

#[test]
fn rule001_golden_values_for_a_known_input() {
    assert_eq!(i16s(&[-1.0, 0.5, 1.0]), vec![-32768, 20479, 32767]);
}

#[test]
fn rule001_truncates_toward_zero() {
    assert_eq!(
        i16s(&[0.1, -0.1, 0.4, -0.5, 0.002, -0.002]),
        vec![4095, -4095, 16383, -20479, 81, -81]
    );
}

#[test]
fn rule001_clipping_limits() {
    assert_eq!(
        i16s(&[
            0.8,
            -0.8,
            0.81,
            -0.81,
            f32::MAX,
            f32::MIN,
            f32::MIN_POSITIVE,
            -0.0
        ]),
        vec![32767, -32767, 32767, -32768, 32767, -32768, 0, 0]
    );
}

#[test]
fn rule001_nan_and_infinities_become_silence() {
    assert_eq!(i16s(&[NAN, 1.0]), vec![0, 32767]);
    assert_eq!(i16s(&[INF, 1.0]), vec![0, 32767]);
    assert_eq!(i16s(&[NINF, -1.0]), vec![0, -32768]);
}

#[test]
fn rule001_empty_and_all_zero() {
    assert_eq!(i16s(&[]), Vec::<i16>::new());
    assert_eq!(i16s(&[0.0, 0.0, 0.0]), vec![0, 0, 0]);
}

#[test]
fn rule001_gain_does_not_depend_on_chunk_peak() {
    let quiet = i32::from(i16s(&[0.1])[0]);
    let loud = i32::from(i16s(&[0.4])[0]);
    assert!((loud - 4 * quiet).abs() <= 4, "{quiet} {loud}");
    assert_eq!((quiet, loud), (4095, 16383));
}

#[test]
fn rule001_wave_bytes_are_headerless_little_endian_pcm() {
    assert_eq!(
        samples(&[-1.0, 0.5, 1.0, NAN]).as_wave_bytes(),
        vec![0x00, 0x80, 0xFF, 0x4F, 0xFF, 0x7F, 0x00, 0x00]
    );
    assert_eq!(samples(&[]).as_wave_bytes(), Vec::<u8>::new());
}

#[test]
fn accessors_and_conversions_expose_the_same_data() {
    let mut buffer = AudioSamples::new(vec![1.0, 2.0]);
    assert_eq!(buffer.as_slice(), &[1.0, 2.0]);
    assert_eq!(buffer.as_vec(), &vec![1.0, 2.0]);
    assert_eq!((buffer.len(), buffer.is_empty()), (2, false));
    buffer.as_mut_vec().push(3.0);
    let copy = buffer.clone();
    assert_eq!(buffer.take(), vec![1.0, 2.0, 3.0]);
    assert_eq!((buffer.len(), buffer.is_empty()), (0, true));
    assert_eq!(Vec::<f32>::from(copy.clone()), vec![1.0, 2.0, 3.0]);
    assert_eq!(
        copy.clone().into_iter().collect::<Vec<_>>(),
        vec![1.0, 2.0, 3.0]
    );
    assert_eq!(copy.into_vec(), vec![1.0, 2.0, 3.0]);
    assert!(AudioSamples::default().is_empty());
    assert_eq!(format!("{:?}", samples(&[1.0])), "AudioSamples([1.0])");
}

#[test]
fn take_range_clamps_end_to_available_length() {
    let mut buffer = samples(&[1.0, 2.0, 3.0]);
    assert_eq!(buffer.take_range(1..100), vec![2.0, 3.0]);
    assert_eq!(buffer.into_vec(), vec![1.0]);
}

#[test]
fn take_range_clamps_start_beyond_the_buffer() {
    let mut buffer = samples(&[1.0, 2.0, 3.0]);
    assert_eq!(buffer.take_range(5..100), Vec::<f32>::new());
    assert_eq!(buffer.into_vec(), vec![1.0, 2.0, 3.0]);
}

#[test]
fn take_range_reversed_and_middle_and_empty() {
    let mut buffer = samples(&[1.0, 2.0, 3.0, 4.0]);
    assert_eq!(
        buffer.take_range(Range { start: 3, end: 1 }),
        Vec::<f32>::new()
    );
    assert_eq!(buffer.take_range(1..3), vec![2.0, 3.0]);
    assert_eq!(buffer.into_vec(), vec![1.0, 4.0]);
    assert_eq!(samples(&[]).take_range(0..1), Vec::<f32>::new());
}

#[test]
fn merge_appends_other_samples_in_order() {
    let mut first = samples(&[1.0, 2.0]);
    first.merge(samples(&[3.0, 4.0]));
    first.merge(samples(&[]));
    assert_eq!(first.into_vec(), vec![1.0, 2.0, 3.0, 4.0]);
}

fn normalized(values: &[f32], limit: f32) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.normalize(limit);
    buffer.into_vec()
}

#[test]
fn rule018_loud_audio_is_scaled_to_the_limit() {
    assert_values(
        &normalized(&[0.0, 0.1, 2.2, 0.0, 0.5, 0.0, 0.7, 0.0], 1.0),
        &[0.0, 0.1 / 2.2, 1.0, 0.0, 0.5 / 2.2, 0.0, 0.7 / 2.2, 0.0],
    );
    assert_values(&normalized(&[2.0, -1.0, 0.5], 1.0), &[1.0, -0.5, 0.25]);
    assert_values(&normalized(&[2.0, -1.0], 0.5), &[0.5, -0.25]);
}

#[test]
fn rule018_uses_peak_magnitude_of_negative_samples() {
    assert_values(&normalized(&[-5.0, 0.1], 1.0), &[-1.0, 0.1 / 5.0]);
}

#[test]
fn rule018_quiet_audio_is_left_alone() {
    assert_values(&normalized(&[0.5, -0.25], 1.0), &[0.5, -0.25]);
    assert_values(&normalized(&[0.0, 0.0], 1.0), &[0.0, 0.0]);
    assert_values(&normalized(&[], 0.0), &[]);
}

#[test]
fn rule018_non_finite_samples_become_zero_and_do_not_set_the_peak() {
    assert_values(&normalized(&[NAN, 2.0], 1.0), &[0.0, 1.0]);
    assert_values(&normalized(&[INF, 0.5], 1.0), &[0.0, 0.5]);
    assert_values(&normalized(&[NINF, NAN, INF], 1.0), &[0.0, 0.0, 0.0]);
}

#[test]
fn rule018_limit_zero_silences_the_buffer() {
    assert_values(&normalized(&[0.5, -2.0, NAN], 0.0), &[0.0, 0.0, 0.0]);
    assert_values(&normalized(&[0.0, 0.0, INF], 0.0), &[0.0, 0.0, 0.0]);
}

#[test]
fn rule018_negative_limit_silences_the_buffer() {
    assert_values(&normalized(&[0.5, -0.25], -1.0), &[0.0, 0.0]);
    assert_values(&normalized(&[0.0], -1.0), &[0.0]);
}

#[test]
fn rule018_non_finite_limits() {
    assert_values(&normalized(&[0.5, NAN], NAN), &[0.0, 0.0]);
    assert_values(&normalized(&[0.5, -0.5], NINF), &[0.0, 0.0]);
    assert_values(&normalized(&[2.0, 0.0], INF), &[2.0, 0.0]);
}

#[test]
fn rule014_empty_window_is_a_noop() {
    let mut buffer = samples(&[]);
    assert_eq!(buffer.apply_hanning_window(), Ok(()));
    assert!(buffer.is_empty());
}

#[test]
fn rule014_single_sample_is_an_error_and_leaves_the_sample() {
    let mut buffer = samples(&[1.0]);
    assert_eq!(
        buffer.apply_hanning_window(),
        Err(AudioOpsError::InvalidWindowLength(1))
    );
    assert_eq!(buffer.into_vec(), vec![1.0]);
}

#[test]
fn rule014_error_display_and_error_trait() {
    let error: Box<dyn std::error::Error> = Box::new(AudioOpsError::InvalidWindowLength(1));
    assert_eq!(error.to_string(), "invalid window length: 1");
    assert_eq!(
        format!("{:?}", AudioOpsError::InvalidWindowLength(1)),
        "InvalidWindowLength(1)"
    );
}

fn overlapped(head: &[f32], tail: &[f32], overlap: usize) -> Vec<f32> {
    let mut head = samples(head);
    let mut other = samples(tail);
    head.overlap_with(&mut other, overlap);
    assert_values(other.as_slice(), tail);
    head.into_vec()
}

const RAMP: [f32; 8] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];

#[test]
fn rule015_sums_the_overlap_region_instead_of_appending_it() {
    let mix = |i: usize| {
        let g = i as f32 / 3.0;
        RAMP[4 + i] * (1.0 - g) + RAMP[i] * g
    };
    let mut expected = vec![1.0, 2.0, 3.0, 4.0, mix(0), mix(1), mix(2), mix(3)];
    expected.extend([5.0, 6.0, 7.0, 8.0]);
    assert_values(&overlapped(&RAMP, &RAMP, 4), &expected);
}

#[test]
fn rule015_seam_samples_of_equal_buffers_are_unchanged() {
    assert_values(&overlapped(&[1.0; 4], &[1.0; 4], 4), &[1.0; 4]);
    assert_values(&overlapped(&[1.0; 8], &[1.0; 8], 8), &[1.0; 8]);
}

#[test]
fn rule015_overlap_is_clamped_to_the_shorter_buffer() {
    assert_values(
        &overlapped(&[1.0, 2.0], &[3.0, 4.0, 5.0], 100),
        &[1.0, 4.0, 5.0],
    );
    assert_values(&overlapped(&[1.0, 2.0, 9.0], &[3.0], 100), &[1.0, 2.0, 6.0]);
}

#[test]
fn rule015_golden_values_for_overlap_of_two_and_three() {
    assert_values(&overlapped(&[1.0, 2.0], &[3.0, 4.0], 2), &[1.0, 4.0]);
    assert_values(&overlapped(&[0.0; 3], &[1.0; 3], 3), &[0.0, 0.5, 1.0]);
}

#[test]
fn rule015_single_sample_overlap_averages() {
    assert_values(&overlapped(&[1.0, 2.0], &[3.0, 4.0], 1), &[1.0, 2.5, 4.0]);
}

#[test]
fn rule015_zero_overlap_and_empty_sides_append() {
    assert_values(&overlapped(&[1.0], &[2.0], 0), &[1.0, 2.0]);
    assert_values(&overlapped(&[], &[2.0, 3.0], 5), &[2.0, 3.0]);
    assert_values(&overlapped(&[1.0], &[], 5), &[1.0]);
}

#[test]
fn rule015_non_finite_values_blend_as_silence() {
    assert_values(&overlapped(&[1.0, 1.0], &[INF, 1.0], 2), &[1.0, 1.0]);
    assert_values(&overlapped(&[1.0], &[NAN], 1), &[0.5]);
}

fn overlapped_frames(tail: &[f32], head: &[f32], frames: usize, channels: usize) -> Vec<f32> {
    let mut buffer = samples(tail);
    buffer.overlap_frames_with(&samples(head), frames, channels);
    buffer.into_vec()
}

#[test]
fn overlap_frames_gives_every_channel_the_same_gain() {
    assert_values(
        &overlapped_frames(&[1.0; 6], &[3.0; 6], 3, 2),
        &[1.0, 1.0, 2.0, 2.0, 3.0, 3.0],
    );
    assert_values(
        &overlapped_frames(&[1.0; 4], &[3.0; 4], 1, 2),
        &[1.0, 1.0, 2.0, 2.0, 3.0, 3.0],
    );
}

#[test]
fn overlap_frames_drops_partial_frames() {
    assert_values(
        &overlapped_frames(&[1.0, 2.0, 9.0], &[3.0, 4.0, 9.0], 0, 2),
        &[1.0, 2.0, 3.0, 4.0],
    );
}

#[test]
fn strip_silent_frames_keeps_whole_frames() {
    let mut buffer = samples(&[0.0, 0.9, 0.0, 0.0, f32::NAN, 0.0, 0.0, 0.0, 0.7]);
    buffer.strip_silent_frames(0..3, 0.1, 2);
    assert_values(&buffer.into_vec(), &[0.0, 0.9, 0.0, 0.0]);
}

#[test]
fn strip_silent_frames_leaves_frames_outside_the_range() {
    let mut buffer = samples(&[0.0; 6]);
    buffer.strip_silent_frames(1..2, 0.1, 2);
    assert_values(&buffer.into_vec(), &[0.0; 4]);
}

fn faded_in(values: &[f32], n: usize) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.fade_in(n);
    buffer.into_vec()
}

fn faded_out(values: &[f32], n: usize) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.fade_out(n);
    buffer.into_vec()
}

fn crossfaded(values: &[f32], n: usize) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.crossfade(n);
    buffer.into_vec()
}

#[test]
fn rule016_fade_in_divides_by_span() {
    let expected = [
        0.0,
        2.0 * gain(1, 4),
        3.0 * gain(2, 4),
        4.0 * gain(3, 4),
        5.0,
        6.0,
        7.0,
        8.0,
    ];
    assert_values(&faded_in(&RAMP, 4), &expected);
    assert!(faded_in(&[1.0; 4], 4)[3] < 1.0);
}

#[test]
fn rule016_fade_out_mirrors_fade_in() {
    let expected = [
        1.0,
        2.0,
        3.0,
        4.0,
        5.0 * gain(3, 4),
        6.0 * gain(2, 4),
        7.0 * gain(1, 4),
        0.0,
    ];
    assert_values(&faded_out(&RAMP, 4), &expected);
}

#[test]
fn rule016_fades_clamp_span_to_length() {
    assert_values(&faded_in(&[1.0, 1.0], 100), &[0.0, gain(1, 2)]);
    assert_values(&faded_out(&[1.0, 1.0], 100), &[gain(1, 2), 0.0]);
    assert_values(&faded_in(&[5.0], 1), &[0.0]);
    assert_values(&faded_out(&[5.0], 1), &[0.0]);
}

#[test]
fn rule016_fades_with_zero_span_or_empty_buffer_do_nothing() {
    assert_values(&faded_in(&[5.0], 0), &[5.0]);
    assert_values(&faded_out(&[5.0], 0), &[5.0]);
    assert_values(&faded_in(&[], 4), &[]);
    assert_values(&faded_out(&[], 4), &[]);
}

#[test]
fn rule016_fades_silence_non_finite_samples() {
    assert_values(&faded_in(&[INF, NAN], 2), &[0.0, 0.0]);
    assert_values(&faded_out(&[NAN, INF], 2), &[0.0, 0.0]);
    assert_values(&crossfaded(&[1.0, INF, NAN, 1.0], 2), &[0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn rule016_crossfade_divides_by_span_minus_one() {
    let (a, b, c) = (gain(0, 3), gain(1, 3), gain(2, 3));
    assert_values(
        &crossfaded(&[1.0; 10], 4),
        &[a, b, c, 1.0, 1.0, 1.0, 1.0, c, b, a],
    );
}

#[test]
fn rule016_crossfade_golden_values_for_a_span_of_two() {
    assert_values(
        &crossfaded(&[1.0; 8], 2),
        &[0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0],
    );
}

#[test]
fn rule016_crossfade_clamps_to_half_the_length() {
    assert_values(
        &crossfaded(&[1.0; 6], 100),
        &[0.0, gain(1, 2), 1.0, 1.0, gain(1, 2), 0.0],
    );
    assert_values(&crossfaded(&[1.0; 5], 100), &[0.0, 1.0, 1.0, 1.0, 0.0]);
}

#[test]
fn rule016_crossfade_below_span_two_is_a_noop() {
    let input = [1.0, 2.0, 3.0, 4.0];
    assert_values(&crossfaded(&input, 1), &input);
    assert_values(&crossfaded(&input, 0), &input);
    assert_values(&crossfaded(&[1.0, 2.0, 3.0], 9), &[1.0, 2.0, 3.0]);
    assert_values(&crossfaded(&[], 9), &[]);
}

fn above(values: &[f32], range: std::ops::Range<usize>, cutoff: f32) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.zero_samples_above(range, cutoff);
    buffer.into_vec()
}

fn below(values: &[f32], range: std::ops::Range<usize>, cutoff: f32) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.zero_samples_below(range, cutoff);
    buffer.into_vec()
}

const GATE: [f32; 8] = [0.0, 0.1, 2.2, 0.0, 0.5, 0.0, 0.7, 0.0];

#[test]
fn rule017_zero_above_zeroes_values_at_or_above_cutoff_in_range() {
    assert_values(
        &above(&GATE, 0..5, 0.5),
        &[0.0, 0.1, 0.0, 0.0, 0.0, 0.0, 0.7, 0.0],
    );
}

#[test]
fn rule017_zero_below_zeroes_values_at_or_below_cutoff() {
    assert_values(
        &below(&GATE, 0..8, 0.5),
        &[0.0, 0.0, 2.2, 0.0, 0.0, 0.0, 0.7, 0.0],
    );
}

#[test]
fn rule017_cutoffs_compare_signed_values() {
    assert_values(&above(&[-9.0, 9.0], 0..2, 0.5), &[-9.0, 0.0]);
    assert_values(&below(&[-9.0, 9.0], 0..2, 0.5), &[0.0, 9.0]);
}

#[test]
fn rule017_cutoffs_clamp_out_of_range_ranges() {
    assert_values(&above(&[1.0, 2.0, 3.0], 1..100, 1.5), &[1.0, 0.0, 0.0]);
    assert_values(&below(&[1.0, 2.0, 3.0], 1..100, 2.5), &[1.0, 0.0, 3.0]);
    assert_values(&above(&[1.0], 5..9, 0.0), &[1.0]);
    assert_values(&below(&[1.0], 5..9, 9.0), &[1.0]);
}

#[test]
fn rule017_cutoffs_ignore_reversed_ranges() {
    let reversed = Range { start: 10, end: 1 };
    assert_values(
        &above(&[1.0, 2.0, 3.0], reversed.clone(), 0.0),
        &[1.0, 2.0, 3.0],
    );
    assert_values(&below(&[1.0, 2.0, 3.0], reversed, 9.0), &[1.0, 2.0, 3.0]);
}

#[test]
fn rule017_cutoffs_with_non_finite_samples_and_cutoffs() {
    assert_values(&above(&[NAN], 0..1, 0.5), &[0.0]);
    assert_values(&below(&[NAN], 0..1, 0.5), &[0.0]);
    assert_values(&above(&[INF, NINF], 0..2, 0.0), &[0.0, 0.0]);
    assert_values(&below(&[INF, NINF], 0..2, 0.0), &[0.0, 0.0]);
    assert_values(&above(&[1.0, -1.0], 0..2, NAN), &[0.0, 0.0]);
    assert_values(&below(&[1.0, -1.0], 0..2, NAN), &[0.0, 0.0]);
}

fn stripped(values: &[f32], range: std::ops::Range<usize>, threshold: f32) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.strip_silence(range, threshold);
    buffer.into_vec()
}

#[test]
fn rule017_strip_removes_samples_at_or_below_threshold() {
    assert_values(&stripped(&GATE, 0..8, 0.0), &[0.1, 2.2, 0.5, 0.7]);
    assert_values(&stripped(&GATE, 0..8, 0.5), &[2.2, 0.7]);
}

#[test]
fn rule017_strip_compares_magnitude() {
    assert_values(&stripped(&[-0.9, 0.0, 0.8, -0.05], 0..4, 0.1), &[-0.9, 0.8]);
}

#[test]
fn rule017_strip_drops_single_samples_not_whole_frames() {
    assert_values(&stripped(&[0.8, 0.0, 0.0, 0.6], 0..4, 0.1), &[0.8, 0.6]);
    assert_values(&stripped(&[0.8, 0.0, 0.6], 0..3, 0.1), &[0.8, 0.6]);
}

#[test]
fn rule017_strip_clamps_ranges() {
    assert_values(&stripped(&[1.0, 0.0, 3.0], 1..100, 0.0), &[1.0, 3.0]);
    assert_values(&stripped(&[0.0, 0.0], 5..9, 0.0), &[0.0, 0.0]);
    assert_values(
        &stripped(&[0.0, 0.0], Range { start: 2, end: 1 }, 0.0),
        &[0.0, 0.0],
    );
    assert_values(&stripped(&[0.0, 0.0, 0.0], 1..2, 0.0), &[0.0, 0.0]);
    assert_values(&stripped(&[], 0..1, 0.0), &[]);
}

#[test]
fn rule017_strip_drops_non_finite_samples() {
    assert_values(&stripped(&[INF, NAN, NINF, 1.0], 0..4, 0.5), &[1.0]);
}

#[test]
fn strip_silent_frames_treats_non_finite_as_silence() {
    let mut buffer = samples(&[INF, 0.0, NINF, 0.8, NAN, NAN]);
    buffer.strip_silent_frames(0..3, 0.1, 2);
    assert_values(buffer.as_slice(), &[NINF, 0.8]);
}

#[test]
fn strip_silent_frames_with_an_empty_range_only_drops_the_partial_frame() {
    let mut buffer = samples(&[0.0, 0.0, 0.5]);
    buffer.strip_silent_frames(0..0, 0.1, 2);
    assert_values(buffer.as_slice(), &[0.0, 0.0]);
}

#[test]
fn fades_give_every_channel_of_a_frame_the_same_gain() {
    let half = (PI / 4.0).sin();
    let mut buffer = samples(&[1.0; 5]);
    buffer.fade_in_frames(2, 2);
    assert_values(buffer.as_slice(), &[0.0, 0.0, half, half]);

    let mut buffer = samples(&[1.0; 4]);
    buffer.fade_out_frames(2, 2);
    assert_values(buffer.as_slice(), &[half, half, 0.0, 0.0]);

    let mut buffer = samples(&[1.0; 9]);
    buffer.crossfade_frames(2, 2);
    assert_values(buffer.as_slice(), &[0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
}

#[test]
fn hann_window_gives_every_channel_of_a_frame_the_same_gain() {
    let mut mono = samples(&[1.0; 4]);
    mono.apply_hanning_window().unwrap();
    let mut stereo = samples(&[1.0; 9]);
    stereo.apply_hanning_window_frames(2).unwrap();
    let expected: Vec<f32> = mono
        .into_vec()
        .into_iter()
        .flat_map(|gain| [gain, gain])
        .collect();
    assert_values(stereo.as_slice(), &expected);
}

#[test]
fn rule017_strip_odd_thresholds() {
    assert_values(&stripped(&[0.0, NAN, 1.0], 0..3, -1.0), &[0.0, 1.0]);
    assert_values(&stripped(&[INF, 1.0], 0..2, NAN), &[]);
    assert_values(&stripped(&[INF, 1.0], 0..2, INF), &[]);
}

fn trimmed(values: &[f32], threshold: f32, channels: usize) -> Vec<f32> {
    let mut buffer = samples(values);
    buffer.trim_trailing_silence(threshold, channels);
    buffer.into_vec()
}

#[test]
fn rule017_trim_removes_trailing_run_at_or_below_threshold() {
    assert_values(
        &trimmed(&[0.8, -0.6, 0.02, 0.01, -0.005, 0.0], 0.015, 1),
        &[0.8, -0.6, 0.02],
    );
    assert_values(&trimmed(&[0.8, 0.5, -0.5], 0.5, 1), &[0.8]);
}

#[test]
fn rule017_trim_keeps_mid_buffer_quiet_and_loud_buffers() {
    let quiet_middle = [0.8, 0.01, 0.0, 0.01, -0.6];
    assert_values(&trimmed(&quiet_middle, 0.015, 1), &quiet_middle);
    assert_values(&trimmed(&[0.8, -0.6, 0.9], 0.015, 1), &[0.8, -0.6, 0.9]);
}

#[test]
fn rule017_trim_clears_all_silent_and_empty_buffers() {
    assert_values(&trimmed(&[0.01, -0.005, 0.0], 0.015, 1), &[]);
    assert_values(&trimmed(&[], 0.015, 1), &[]);
}

#[test]
fn rule017_trim_treats_trailing_non_finite_as_silence() {
    assert_values(&trimmed(&[0.8, -0.6, INF, NINF], 0.015, 1), &[0.8, -0.6]);
    assert_values(&trimmed(&[0.8, -0.6, NAN], 0.015, 1), &[0.8, -0.6]);
    assert_values(&trimmed(&[NAN, 0.8], 0.015, 1), &[NAN, 0.8]);
}

#[test]
fn rule017_trim_works_on_whole_frames() {
    assert_values(&trimmed(&[0.8, 0.0], 0.015, 2), &[0.8, 0.0]);
    assert_values(&trimmed(&[0.0, 0.8, 0.0, 0.0], 0.015, 2), &[0.0, 0.8]);
    assert_values(&trimmed(&[0.8, 0.6, 0.0, 0.0], 0.015, 2), &[0.8, 0.6]);
}

#[test]
fn rule017_trim_drops_the_incomplete_last_frame() {
    assert_values(&trimmed(&[0.8, 0.8, 0.9], 0.015, 2), &[0.8, 0.8]);
    assert_values(&trimmed(&[0.9], 0.015, 2), &[]);
    assert_values(&trimmed(&[0.9, 0.9], 0.015, usize::MAX), &[]);
}

#[test]
fn rule017_trim_treats_zero_channels_as_one() {
    assert_values(&trimmed(&[0.8, 0.0, 0.0], 0.015, 0), &[0.8]);
}

#[test]
fn rule017_trim_odd_thresholds() {
    assert_values(&trimmed(&[1.0, 0.0, 0.0], -1.0, 1), &[1.0, 0.0, 0.0]);
    assert_values(&trimmed(&[1.0], NAN, 1), &[]);
    assert_values(&trimmed(&[1.0], INF, 1), &[]);
}

#[test]
fn rule078_decibels() {
    let db = samples(&[1.0, 0.5, -0.5, 10.0]).to_decibel();
    assert_eq!(db[0], 0.0);
    assert!((db[1] + 6.0206).abs() < 1e-4, "{}", db[1]);
    assert_eq!(db[2], db[1]);
    assert_eq!(db[3], 20.0);
}

#[test]
fn rule078_decibels_of_special_values() {
    assert_values(
        &samples(&[0.0, -0.0, INF, NINF, NAN]).to_decibel(),
        &[NINF, NINF, INF, INF, NAN],
    );
    assert_values(&samples(&[]).to_decibel(), &[]);
}
