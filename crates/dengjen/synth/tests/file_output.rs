//! RULE-117, `synthesize_to_file`: WAV layout, empty output, first error aborts.
mod common;

use common::*;
use std::path::PathBuf;

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

struct Wav {
    channels: u16,
    rate: u32,
    bits: u16,
    samples: Vec<i16>,
}

fn parse(path: &std::path::Path) -> Wav {
    let bytes = std::fs::read(path).expect("wav file");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let (mut pos, mut fmt, mut data) = (12, None, None);
    while pos + 8 <= bytes.len() {
        let size =
            u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().expect("4 bytes")) as usize;
        let end = (pos + 8 + size).min(bytes.len());
        match &bytes[pos..pos + 4] {
            b"fmt " => fmt = Some(bytes[pos + 8..end].to_vec()),
            b"data" => data = Some(bytes[pos + 8..end].to_vec()),
            _ => {}
        }
        pos = end + (size % 2);
    }
    let fmt = fmt.expect("fmt chunk");
    let data = data.expect("data chunk");
    Wav {
        channels: u16::from_le_bytes([fmt[2], fmt[3]]),
        rate: u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]),
        bits: u16::from_le_bytes([fmt[14], fmt[15]]),
        samples: data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect(),
    }
}

fn pcm(x: f32) -> i16 {
    (x * 1.25 * 32767.0).clamp(-32768.0, 32767.0) as i16
}

fn file_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("out.wav")
}

#[test]
fn rule117_writes_a_wav_with_the_models_format_and_the_shaped_samples() {
    let body = vec![0.4_f32; 100];
    let (s, _) = Fake::new(vec![Sentence::audio(body.clone())])
        .with_format(1000, 1)
        .synth();
    let dir = temp();
    let path = file_in(&dir);
    s.synthesize_to_file(&path, "t".to_string(), None)
        .expect("written");
    let wav = parse(&path);
    assert_eq!((wav.channels, wav.rate, wav.bits), (1, 1000, 16));
    assert_eq!(wav.samples.len(), 100);
    assert_eq!(wav.samples[0], 16383);
    let expected: Vec<i16> = shaped(&body, 1000, 1).into_iter().map(pcm).collect();
    for (got, want) in wav.samples.iter().zip(expected) {
        assert!(
            (i32::from(*got) - i32::from(want)).abs() <= 1,
            "{got} vs {want}"
        );
    }
}

#[test]
fn rule117_writes_stereo_headers_and_every_sentence_in_order() {
    let sentences = vec![
        Sentence::audio(vec![0.4; 40]),
        Sentence::audio(vec![-0.4; 40]),
    ];
    let (s, _) = Fake::new(sentences).with_format(8000, 2).synth();
    let dir = temp();
    let path = file_in(&dir);
    s.synthesize_to_file(&path, "t".to_string(), None)
        .expect("written");
    let wav = parse(&path);
    assert_eq!((wav.channels, wav.rate), (2, 8000));
    assert_eq!(wav.samples.len(), 80);
    let expected: Vec<i16> = [shaped(&[0.4; 40], 8000, 2), shaped(&[-0.4; 40], 8000, 2)]
        .concat()
        .into_iter()
        .map(pcm)
        .collect();
    assert!(wav
        .samples
        .iter()
        .zip(&expected)
        .all(|(g, w)| (i32::from(*g) - i32::from(*w)).abs() <= 1));
    assert!(wav.samples[0] > 0 && wav.samples[40] < 0);
}

#[test]
fn rule117_empty_output_is_the_no_speech_data_error_and_creates_no_file() {
    let (s, _) = Fake::new(vec![Sentence::audio(quiet(50))])
        .with_format(1000, 1)
        .synth();
    let dir = temp();
    let path = file_in(&dir);
    let error = expect_err(s.synthesize_to_file(&path, "t".to_string(), None));
    assert!(matches!(error, DengjenError::OperationError(m) if m == "No speech data to write"));
    assert!(!path.exists());
}

#[test]
fn rule117_the_first_failing_sentence_aborts_and_no_file_is_written() {
    let sentences = vec![
        Sentence::audio(loud(50)),
        Sentence::failing("sentence broke"),
    ];
    let (s, _) = Fake::new(sentences).with_format(1000, 1).synth();
    let dir = temp();
    let path = file_in(&dir);
    let error = expect_err(s.synthesize_to_file(&path, "t".to_string(), None));
    assert!(matches!(error, DengjenError::InferenceError(m) if m == "sentence broke"));
    assert!(!path.exists());
}

#[test]
fn rule117_an_unwritable_destination_is_an_error() {
    let (s, _) = Fake::new(vec![Sentence::audio(loud(50))])
        .with_format(1000, 1)
        .synth();
    let dir = temp();
    let path = dir.path().join("missing_dir").join("out.wav");
    assert!(s.synthesize_to_file(&path, "t".to_string(), None).is_err());
}

#[test]
fn rule117_a_config_is_applied_before_writing() {
    let (s, _) = Fake::new(vec![Sentence::audio(vec![0.4; 100])])
        .with_format(1000, 1)
        .synth();
    let dir = temp();
    let path = file_in(&dir);
    s.synthesize_to_file(&path, "t".to_string(), cfg(None, None, None, Some(100)))
        .expect("ok");
    let wav = parse(&path);
    assert_eq!(wav.samples.len(), 200);
    assert!(wav.samples[100..].iter().all(|x| *x == 0));
}
