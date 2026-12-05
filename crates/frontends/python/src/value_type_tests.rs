use super::*;
use dengjen_tts_core::AudioSamples;
use std::io::Read;

#[test]
fn py_wave_info_exposes_the_wrapped_audio_info_fields() {
    let info = AudioInfo {
        sample_rate: 22050,
        num_channels: 1,
        sample_width: 2,
    };
    let py_info = PyWaveInfo::from(info);
    assert_eq!(py_info.get_sample_rate(), 22050);
    assert_eq!(py_info.get_num_channels(), 1);
    assert_eq!(py_info.get_sample_width(), 2);
}

#[test]
fn py_audio_output_config_new_stores_every_field() {
    let config = PyAudioOutputConfig::new(Some(150), Some(80), Some(50), Some(200));
    let inner: AudioOutputConfig = config.into();
    assert_eq!(inner.rate, Some(150));
    assert_eq!(inner.volume, Some(80));
    assert_eq!(inner.pitch, Some(50));
    assert_eq!(inner.appended_silence_ms, Some(200));
}

#[test]
fn py_audio_output_config_new_accepts_all_none() {
    let config = PyAudioOutputConfig::new(None, None, None, None);
    let inner: AudioOutputConfig = config.into();
    assert_eq!(inner.rate, None);
    assert_eq!(inner.volume, None);
    assert_eq!(inner.pitch, None);
    assert_eq!(inner.appended_silence_ms, None);
}

fn sample_wave_samples() -> WaveSamples {
    WaveSamples(Audio::new(
        AudioSamples::new(vec![0.0, 0.25, -0.25, 0.5]),
        22050,
        Some(3.5),
    ))
}

#[test]
fn wave_samples_getters_reflect_the_wrapped_audio() {
    let samples = sample_wave_samples();
    assert_eq!(samples.sample_rate(), 22050);
    assert_eq!(samples.num_channels(), 1);
    assert_eq!(samples.sample_width(), 2);
    assert_eq!(samples.inference_ms(), Some(3.5));
}

#[test]
fn wave_samples_save_to_file_writes_a_readable_wav() {
    let samples = sample_wave_samples();
    let dir = std::env::temp_dir().join(format!("dengjen-python-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wave_samples_save_to_file_writes_a_readable_wav.wav");
    let path_str = path.to_str().unwrap();

    samples.save_to_file(path_str).unwrap();

    let mut file = std::fs::File::open(&path).unwrap();
    let mut header = [0u8; 4];
    file.read_exact(&mut header).unwrap();
    assert_eq!(&header, b"RIFF");

    std::fs::remove_file(&path).ok();
}

#[test]
fn wave_samples_save_to_file_reports_the_underlying_error() {
    let samples = sample_wave_samples();
    let result = samples.save_to_file("/nonexistent-directory-dengjen-test/out.wav");
    assert!(result.is_err());
}

#[test]
fn piper_scales_new_stores_every_field() {
    let scales = PiperScales::new(0.9, 0.5, 0.7);
    assert_eq!(scales.length_scale, 0.9);
    assert_eq!(scales.noise_scale, 0.5);
    assert_eq!(scales.noise_w, 0.7);
}
