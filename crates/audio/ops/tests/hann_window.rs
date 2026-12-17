use dengjen_audio_ops::{AudioOpsError, AudioSamples};
use std::f32::consts::PI;

fn window(length: usize) -> Result<Vec<f32>, AudioOpsError> {
    let mut buffer = AudioSamples::new(vec![1.0; length]);
    buffer.apply_hanning_window()?;
    Ok(buffer.into_vec())
}

fn formula(length: usize) -> Vec<f32> {
    let step = 2.0 * PI / (length - 1) as f32;
    (0..length)
        .map(|n| 0.5 - 0.5 * (step * n.min(length - 1 - n) as f32).cos())
        .collect()
}

#[test]
fn rule014_length_zero_is_accepted_as_a_noop() {
    assert_eq!(window(0), Ok(vec![]));
}

#[test]
fn rule014_length_one_is_an_error() {
    assert_eq!(window(1), Err(AudioOpsError::InvalidWindowLength(1)));
}

#[test]
fn rule014_small_windows() {
    assert_eq!(window(2), Ok(vec![0.0, 0.0]));
    assert_eq!(window(3), Ok(vec![0.0, 1.0, 0.0]));
    let four = window(4).unwrap();
    assert_eq!((four[0], four[3]), (0.0, 0.0));
    assert!(
        (four[1] - 0.75).abs() < 1e-6 && four[1] == four[2],
        "{four:?}"
    );
}

#[test]
fn rule014_cached_length_starts_ends_at_zero_and_peaks_near_the_center() {
    let values = window(64).unwrap();
    assert_eq!(values.len(), 64);
    assert_eq!((values[0], values[63]), (0.0, 0.0));
    let max = values.iter().copied().fold(f32::MIN, f32::max);
    let peak = values.iter().position(|&v| v == max).unwrap();
    assert!((28..36).contains(&peak), "{peak}");
}

#[test]
fn rule014_cached_and_uncached_lengths_match_the_formula_exactly() {
    for length in [10, 63, 64, 65, 128, 256, 512, 1024, 2048, 4096, 4097] {
        assert_eq!(window(length).unwrap(), formula(length), "length {length}");
    }
}

#[test]
fn rule014_window_multiplies_the_samples() {
    let mut buffer = AudioSamples::new(vec![2.0, -3.0, 4.0]);
    buffer.apply_hanning_window().unwrap();
    assert_eq!(buffer.into_vec(), vec![0.0, -3.0, 0.0]);
}

#[test]
fn rule014_non_finite_samples_are_not_sanitised() {
    let mut buffer = AudioSamples::new(vec![f32::INFINITY, f32::NAN, 1.0]);
    buffer.apply_hanning_window().unwrap();
    let values = buffer.into_vec();
    assert!(values[0].is_nan() && values[1].is_nan(), "{values:?}");
    assert_eq!(values[2], 0.0);
}
