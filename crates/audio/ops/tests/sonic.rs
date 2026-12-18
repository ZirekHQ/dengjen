use dengjen_audio_ops::{SonicError, SonicStream};

fn run(channels: u32, speed: f32, volume: f32, input: &[f32]) -> Vec<f32> {
    let mut stream = SonicStream::new(22_050, channels).unwrap();
    stream.set_speed(speed);
    stream.set_pitch(1.0);
    stream.set_volume(volume);
    stream.write_f32(input);
    stream.flush();
    let available = stream.available_frames();
    stream.read_f32(available)
}

fn quantized(value: i16) -> f32 {
    f32::from(value) / 32767.0
}

#[test]
fn reexport_rejects_bad_dimensions() {
    assert!(matches!(
        SonicStream::new(0, 1),
        Err(SonicError::SampleRateOutOfRange(0))
    ));
    assert!(matches!(
        SonicStream::new(22_050, 0),
        Err(SonicError::ChannelsOutOfRange(0))
    ));
}

#[test]
fn reexport_unit_settings_quantize_and_clamp_to_16_bit() {
    assert_eq!(
        run(1, 1.0, 1.0, &[0.5, -0.5, 2.0, -2.0, f32::NAN]),
        [16383, -16383, 32767, -32767, -32767].map(quantized)
    );
}

#[test]
fn reexport_drops_a_trailing_partial_frame() {
    assert_eq!(
        run(2, 1.0, 1.0, &[0.5, -0.5, 0.5]),
        [16383, -16383].map(quantized)
    );
}

#[test]
fn reexport_volume_scales_samples() {
    assert_eq!(run(1, 1.0, 0.5, &[0.5]), [quantized(8191)]);
}

#[test]
fn reexport_double_speed_halves_silence() {
    let output = run(1, 2.0, 1.0, &[0.0; 22_050]);
    assert_eq!(output.len(), 11_025);
    assert!(output.iter().all(|&s| s == 0.0));
}

#[test]
fn reexport_empty_input_produces_no_output() {
    assert!(run(1, 1.0, 1.0, &[]).is_empty());
}
