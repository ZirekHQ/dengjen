mod common;

use common::TempDir;
use dengjen_audio_ops::{Audio, AudioSamples};

fn clip(len: usize, rate: usize, inference_ms: Option<f32>) -> Audio {
    Audio::new(AudioSamples::new(vec![0.0; len]), rate, inference_ms)
}

#[test]
fn new_fixes_mono_16_bit_and_exposes_the_samples() {
    let audio = Audio::new(AudioSamples::new(vec![0.5, -1.0]), 22050, Some(3.0));
    let info = audio.info.clone();
    assert_eq!(
        (info.sample_rate, info.num_channels, info.sample_width),
        (22050, 1, 2)
    );
    assert_eq!((audio.len(), audio.is_empty()), (2, false));
    assert_eq!(audio.inference_ms(), Some(3.0));
    assert_eq!(audio.inference_ms, Some(3.0));
    assert_eq!(audio.samples.as_slice(), &[0.5, -1.0]);
    assert_eq!(audio.clone().into_vec(), vec![0.5, -1.0]);
    assert_eq!(audio.into_iter().collect::<Vec<_>>(), vec![0.5, -1.0]);
    assert!(clip(0, 1, None).is_empty());
}

#[test]
fn rule001_audio_wave_bytes_are_raw_pcm() {
    let audio = Audio::new(AudioSamples::new(vec![0.5, -1.0]), 22050, None);
    assert_eq!(audio.as_wave_bytes(), vec![0xFF, 0x4F, 0x00, 0x80]);
}

#[test]
fn rule078_duration_and_real_time_factor() {
    let audio = clip(22050, 22050, Some(250.0));
    assert_eq!(audio.duration_ms(), 1000.0);
    assert_eq!(audio.real_time_factor(), Some(0.25));
    assert_eq!(clip(100, 100, Some(50.0)).real_time_factor(), Some(0.05));
}

#[test]
fn rule078_no_inference_time_gives_none() {
    assert_eq!(clip(100, 100, None).real_time_factor(), None);
}

#[test]
fn rule078_zero_duration_gives_zero_factor() {
    assert_eq!(clip(0, 100, Some(5.0)).duration_ms(), 0.0);
    assert_eq!(clip(0, 100, Some(5.0)).real_time_factor(), Some(0.0));
}

#[test]
fn rule078_duration_counts_frames() {
    let mut audio = clip(200, 100, None);
    audio.info.num_channels = 2;
    assert_eq!(audio.duration_ms(), 1000.0);
}

#[test]
fn rule078_sample_rate_zero() {
    assert_eq!(clip(1, 0, Some(5.0)).duration_ms(), f32::INFINITY);
    assert_eq!(clip(1, 0, Some(5.0)).real_time_factor(), Some(0.0));
    assert_eq!(clip(0, 0, None).duration_ms(), 0.0);
    assert_eq!(clip(0, 0, Some(5.0)).real_time_factor(), Some(0.0));
}

#[test]
fn rule078_non_finite_inference_time_passes_through() {
    assert!(clip(1, 1, Some(f32::NAN))
        .real_time_factor()
        .unwrap()
        .is_nan());
    assert_eq!(
        clip(1, 1, Some(f32::INFINITY)).real_time_factor(),
        Some(f32::INFINITY)
    );
}

#[test]
fn rule108_rule155_save_to_file_writes_converted_samples() {
    let dir = TempDir::new();
    let path = dir.path().join("a.wav");
    let audio = Audio::new(AudioSamples::new(vec![0.5, f32::NAN]), 8000, None);
    audio.save_to_file(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), 48);
    assert_eq!(&bytes[22..24], &1u16.to_le_bytes());
    assert_eq!(&bytes[24..28], &8000u32.to_le_bytes());
    assert_eq!(&bytes[34..36], &16u16.to_le_bytes());
    assert_eq!(&bytes[44..], &[0xFF, 0x4F, 0, 0]);
    assert_eq!(dir.entries(), ["a.wav"]);
}

#[test]
fn rule108_save_to_file_uses_the_info_fields() {
    let dir = TempDir::new();
    let path = dir.path().join("a.wav");
    let mut audio = clip(2, 8000, None);
    audio.info.sample_width = 4;
    assert!(audio
        .save_to_file(&path)
        .unwrap_err()
        .to_string()
        .contains("sample width 4"));
    audio.info.sample_width = 2;
    audio.info.num_channels = 0;
    assert!(audio
        .save_to_file(&path)
        .unwrap_err()
        .to_string()
        .contains("channel count 0"));
    assert!(dir.entries().is_empty());
}

#[cfg(target_pointer_width = "64")]
#[test]
fn rule108_save_to_file_rejects_each_value_over_32_bits() {
    let dir = TempDir::new();
    let path = dir.path().join("a.wav");
    std::fs::write(&path, b"previous").unwrap();
    type Oversize = (&'static str, fn(&mut Audio));
    let fields: [Oversize; 3] = [
        ("sample rate", |audio| {
            audio.info.sample_rate = (1 << 32) + 8000
        }),
        ("channel count", |audio| {
            audio.info.num_channels = (1 << 32) + 1
        }),
        ("sample width", |audio| {
            audio.info.sample_width = (1 << 32) + 2
        }),
    ];
    for (name, oversize) in fields {
        let mut audio = clip(1, 8000, None);
        oversize(&mut audio);
        let error = audio.save_to_file(&path).unwrap_err().to_string();
        assert!(error.contains(&format!("unsupported {name}")), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
    }
}
