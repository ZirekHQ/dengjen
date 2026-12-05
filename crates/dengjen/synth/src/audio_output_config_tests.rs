use super::*;

fn sine_samples(n: usize) -> Vec<f32> {
    (0..n).map(|i| (i as f32 * 0.01).sin() * 0.5).collect()
}

/// A voiced-speech-like test signal: a 125 Hz tone with two harmonics, slowly gliding.
fn voiced_samples(n: usize, sample_rate: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / sample_rate;
            let f0 = 125.0 + 25.0 * (t * 2.0).sin();
            let phase = std::f32::consts::TAU * f0 * t;
            0.3 * phase.sin() + 0.15 * (2.0 * phase).sin() + 0.05 * (3.0 * phase).sin()
        })
        .collect()
}

fn shape_in_chunks(config: &AudioOutputConfig, input: &[f32], chunk_lens: &[usize]) -> Vec<f32> {
    assert!(
        chunk_lens.iter().any(|&len| len > 0),
        "chunk_lens needs a positive length, or the loop below never consumes the input"
    );
    let mut shaper = StreamShaper::new(config, 22050, 1).unwrap();
    let mut output = Vec::new();
    let mut rest = input;
    for &len in chunk_lens.iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let (chunk, tail) = rest.split_at(len.min(rest.len()));
        output.extend_from_slice(shaper.push(&AudioSamples::from(chunk.to_vec())).as_slice());
        rest = tail;
    }
    output.extend_from_slice(shaper.finish().unwrap().as_slice());
    output
}

/// Largest sample-to-sample step: a click at a chunk seam shows up as a step far larger than
/// anything the smooth test signal contains.
fn max_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn stream_shaper_keeps_chunk_seams_as_smooth_as_whole_sentence_shaping() {
    // Chunk lengths of a realtime Piper stream (55-frame base chunk, hop 256).
    let chunk_lens = [14080, 28928, 43008];
    let input = voiced_samples(3 * 22050, 22050.0);
    for (rate, pitch) in [
        (Some(40), None),
        (Some(100), None),
        (Some(20), None),
        (Some(5), None),
        (None, Some(70)),
        (Some(100), Some(30)),
    ] {
        let config = AudioOutputConfig {
            rate,
            volume: None,
            pitch,
            appended_silence_ms: None,
        };
        let whole = config
            .apply_to_raw_samples(AudioSamples::from(input.clone()), 22050, 1)
            .unwrap();
        let chunked = shape_in_chunks(&config, &input, &chunk_lens);
        // Within 1 ms: at extreme speed-ups sonic's rounding differs by a few samples.
        assert!(
            chunked.len().abs_diff(whole.len()) <= 22050 / 1000,
            "rate {rate:?}, pitch {pitch:?}: chunked shaping gave {} samples, whole {}",
            chunked.len(),
            whole.len()
        );
        // With a fresh, flushed sonic stream per chunk this step was 4-10x larger than the
        // signal's own largest step (0.22-0.58 against 0.056).
        assert!(
            max_step(&chunked) <= max_step(whole.as_slice()) * 1.1,
            "rate {rate:?}, pitch {pitch:?}: a chunk seam left a step of {} (whole sentence: {})",
            max_step(&chunked),
            max_step(whole.as_slice())
        );
    }
}

#[test]
fn stream_shaper_at_2_5x_matches_whole_sentence_shaping_exactly() {
    let config = AudioOutputConfig {
        rate: Some(40),
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    };
    let input = voiced_samples(3 * 22050, 22050.0);
    let whole = config
        .apply_to_raw_samples(AudioSamples::from(input.clone()), 22050, 1)
        .unwrap();
    assert_eq!(
        shape_in_chunks(&config, &input, &[14080, 28928, 43008]).as_slice(),
        whole.as_slice()
    );
}

#[test]
fn stream_shaper_with_volume_zero_mutes_every_chunk() {
    let config = AudioOutputConfig {
        rate: Some(40),
        volume: Some(0),
        pitch: None,
        appended_silence_ms: None,
    };
    let input = voiced_samples(22050, 22050.0);
    let chunked = shape_in_chunks(&config, &input, &[5000]);
    assert!(!chunked.is_empty());
    assert!(chunked.iter().all(|&s| s == 0.0));
}

#[test]
fn stream_shaper_reports_a_sentence_that_sonic_returns_no_audio_for() {
    // A single sample sped up to 5.5x comes out as nothing; whole-sentence shaping
    // (`apply_to_raw_samples`) reports that as an error, and so must the stream shaper.
    let config = AudioOutputConfig {
        rate: Some(100),
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    };
    let whole = config.apply_to_raw_samples(AudioSamples::from(vec![0.25]), 22050, 1);
    let mut shaper = StreamShaper::new(&config, 22050, 1).unwrap();
    assert!(shaper.push(&AudioSamples::from(vec![0.25])).is_empty());
    let streamed = shaper.finish();
    let (Err(whole), Err(streamed)) = (whole, streamed) else {
        panic!("both whole-sentence and streamed shaping should fail");
    };
    assert_eq!(streamed.to_string(), whole.to_string());
}

#[test]
fn stream_shaper_does_not_report_a_sentence_without_audio() {
    let config = AudioOutputConfig {
        rate: Some(100),
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    };
    let mut shaper = StreamShaper::new(&config, 22050, 1).unwrap();
    assert!(shaper.push(&AudioSamples::from(Vec::new())).is_empty());
    assert!(shaper.finish().unwrap().is_empty());
}

/// Runs `process_rt_stream` over `chunks` and returns everything it sent, plus how many items
/// had already been sent when it pulled the last input chunk.
fn run_process_rt_stream(
    chunks: Vec<DengjenResult<AudioSamples>>,
    config: &AudioOutputConfig,
) -> (Vec<DengjenResult<AudioSamples>>, usize) {
    let (tx, rx) = flume::unbounded();
    let probe = rx.clone();
    let last = chunks.len().saturating_sub(1);
    let sent_before_last = std::sync::atomic::AtomicUsize::new(0);
    let observed = chunks.into_iter().enumerate().map(|(index, chunk)| {
        if index == last {
            sent_before_last.store(probe.len(), std::sync::atomic::Ordering::Relaxed);
        }
        chunk
    });
    RealtimeSpeechStream::process_rt_stream(
        Box::new(observed),
        &tx,
        Some(config),
        22050,
        1,
        &CancellationToken::new(),
    )
    .unwrap();
    drop(tx);
    (rx.iter().collect(), sent_before_last.into_inner())
}

#[test]
fn process_rt_stream_sends_the_shaped_sentence_then_its_tail_then_the_appended_silence() {
    let config = AudioOutputConfig {
        rate: Some(40),
        volume: None,
        pitch: None,
        appended_silence_ms: Some(100),
    };
    let input = voiced_samples(3 * 22050, 22050.0);
    let (first, rest) = input.split_at(14080);
    let (second, third) = rest.split_at(28928);
    let chunks = vec![
        Ok(AudioSamples::from(first.to_vec())),
        Ok(AudioSamples::from(Vec::new())),
        Ok(AudioSamples::from(second.to_vec())),
        Ok(AudioSamples::from(third.to_vec())),
    ];

    let (received, sent_before_last) = run_process_rt_stream(chunks, &config);
    let received: Vec<AudioSamples> = received.into_iter().map(|chunk| chunk.unwrap()).collect();

    assert!(
        sent_before_last > 0,
        "shaped speech must go out while the sentence is still arriving, not after it"
    );

    assert!(
        received.iter().all(|chunk| !chunk.is_empty()),
        "empty reads must be skipped, not sent"
    );
    let (silence, speech) = received.split_last().unwrap();
    assert_eq!(
        silence.as_slice(),
        config.generate_silence(100, 22050, 1).unwrap().as_slice(),
        "the appended silence comes last"
    );
    // Without the flushed tail, or with the silence sent before it, the speech would not
    // add up to the whole sentence shaped at once (exact at 2.5x).
    let whole = config
        .apply_to_raw_samples(AudioSamples::from(input.clone()), 22050, 1)
        .unwrap();
    let streamed: Vec<f32> = speech
        .iter()
        .flat_map(|chunk| chunk.as_slice().iter().copied())
        .collect();
    assert_eq!(streamed.as_slice(), whole.as_slice());
}

#[test]
fn process_rt_stream_reports_a_sentence_that_sonic_returns_no_audio_for() {
    let config = AudioOutputConfig {
        rate: Some(100),
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    };
    let (received, _) = run_process_rt_stream(vec![Ok(AudioSamples::from(vec![0.25]))], &config);
    assert_eq!(received.len(), 1);
    let Err(error) = &received[0] else {
        panic!("expected the no-audio error, got audio");
    };
    assert!(error.to_string().contains("Invalid parameter value"));
}

#[test]
fn apply_to_raw_samples_on_empty_input_is_a_noop() {
    let config = AudioOutputConfig {
        rate: Some(50),
        volume: Some(50),
        pitch: Some(50),
        appended_silence_ms: None,
    };
    let result = config
        .apply_to_raw_samples(AudioSamples::from(Vec::new()), 16000, 1)
        .unwrap();
    assert!(result.is_empty());
}

#[test]
fn apply_to_raw_samples_with_no_config_set_preserves_length_and_signal() {
    let config = AudioOutputConfig {
        rate: None,
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    };
    let input = sine_samples(1000);
    let result = config
        .apply_to_raw_samples(AudioSamples::from(input.clone()), 16000, 1)
        .unwrap();
    assert_eq!(result.len(), input.len());
    let max_diff = result
        .as_vec()
        .iter()
        .zip(input.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    assert!(
        max_diff < 0.01,
        "expected near-identity passthrough with no config set, max diff was {max_diff}"
    );
}

#[test]
fn apply_to_raw_samples_with_volume_zero_mutes_the_signal() {
    let config = AudioOutputConfig {
        rate: None,
        volume: Some(0),
        pitch: None,
        appended_silence_ms: None,
    };
    let input = sine_samples(1000);
    let result = config
        .apply_to_raw_samples(AudioSamples::from(input), 16000, 1)
        .unwrap();
    let max_abs = result.as_vec().iter().fold(0f32, |a, &b| a.max(b.abs()));
    assert_eq!(max_abs, 0.0, "volume=0 must mute the signal entirely");
}

#[test]
fn apply_to_raw_samples_with_volume_100_preserves_amplitude() {
    let config = AudioOutputConfig {
        rate: None,
        volume: Some(100),
        pitch: None,
        appended_silence_ms: None,
    };
    let input = sine_samples(1000);
    let result = config
        .apply_to_raw_samples(AudioSamples::from(input), 16000, 1)
        .unwrap();
    let max_abs = result.as_vec().iter().fold(0f32, |a, &b| a.max(b.abs()));
    assert!(
        (max_abs - 0.5).abs() < 0.01,
        "expected peak amplitude close to the input's 0.5, got {max_abs}"
    );
}

#[test]
fn generate_silence_produces_the_expected_sample_count_and_is_silent() {
    let config = AudioOutputConfig {
        rate: None,
        volume: Some(50),
        pitch: None,
        appended_silence_ms: None,
    };
    let silence = config.generate_silence(1000, 16000, 1).unwrap();
    assert_eq!(
        silence.len(),
        16000,
        "1000ms @ 16000Hz must be 16000 samples"
    );
    let max_abs = silence.as_vec().iter().fold(0f32, |a, &b| a.max(b.abs()));
    assert_eq!(max_abs, 0.0, "generated silence must contain only zeros");
}

fn plain_config() -> AudioOutputConfig {
    AudioOutputConfig {
        rate: None,
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    }
}

#[test]
fn synthesis_thread_pool_is_built_once_and_reused() {
    let first = synthesis_thread_pool().unwrap() as *const ThreadPool;
    let second = synthesis_thread_pool().unwrap() as *const ThreadPool;
    assert_eq!(first, second);
}

#[test]
fn generate_silence_rejects_durations_above_the_cap() {
    let result = plain_config().generate_silence(u32::MAX as usize, 22050, 1);
    assert!(matches!(result, Err(DengjenError::InvalidConfiguration(_))));
    let at_cap = plain_config().generate_silence(MAX_APPENDED_SILENCE_MS as usize, 8000, 1);
    assert_eq!(at_cap.unwrap().len(), 8000 * 60);
}

#[test]
fn generate_silence_rejects_overflowing_rate_and_channel_products() {
    let result = plain_config().generate_silence(60_000, usize::MAX, 2);
    assert!(matches!(result, Err(DengjenError::InvalidConfiguration(_))));
}

#[test]
fn apply_with_an_oversized_appended_silence_returns_an_error() {
    let config = AudioOutputConfig {
        appended_silence_ms: Some(u32::MAX),
        ..plain_config()
    };
    let audio = Audio::new(AudioSamples::from(sine_samples(100)), 16000, None);
    assert!(config.apply(audio).is_err());
}

#[test]
fn apply_to_raw_samples_rejects_zero_channels_without_panicking() {
    let result =
        plain_config().apply_to_raw_samples(AudioSamples::from(sine_samples(100)), 16000, 0);
    assert!(matches!(result, Err(DengjenError::OperationError(_))));
}

#[test]
fn apply_to_raw_samples_rejects_sample_rates_beyond_i32() {
    let result =
        plain_config().apply_to_raw_samples(AudioSamples::from(sine_samples(100)), usize::MAX, 1);
    assert!(matches!(result, Err(DengjenError::OperationError(_))));
}

#[test]
fn generate_silence_scales_sample_count_by_channel_count() {
    let config = AudioOutputConfig {
        rate: None,
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    };
    let silence = config.generate_silence(1000, 16000, 2).unwrap();
    assert_eq!(
        silence.len(),
        32000,
        "1000ms @ 16000Hz stereo must be 16000 frames * 2 channels = 32000 samples"
    );
}

#[test]
fn apply_appends_generated_silence_when_configured() {
    let config = AudioOutputConfig {
        rate: None,
        volume: None,
        pitch: None,
        appended_silence_ms: Some(500),
    };
    let samples = AudioSamples::from(sine_samples(100));
    let audio = Audio::new(samples, 16000, None);
    let original_len = audio.len();
    let result = config.apply(audio).unwrap();
    assert_eq!(
        result.len(),
        original_len + 8000,
        "500ms @ 16000Hz of silence (8000 samples) must be appended"
    );
}

#[test]
fn apply_scales_appended_silence_by_rate_exactly_once() {
    let config = AudioOutputConfig {
        rate: Some(100),
        volume: None,
        pitch: None,
        appended_silence_ms: Some(500),
    };
    let raw_samples = sine_samples(100);

    let expected_silence_len = config.generate_silence(500, 16000, 1).unwrap().len();
    let expected_audio_len = config
        .apply_to_raw_samples(AudioSamples::from(raw_samples.clone()), 16000, 1)
        .unwrap()
        .len();

    let audio = Audio::new(AudioSamples::from(raw_samples), 16000, None);
    let result = config.apply(audio).unwrap();

    assert_eq!(result.len(), expected_audio_len + expected_silence_len);
}
