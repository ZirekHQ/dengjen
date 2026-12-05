use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

struct CountingStreamModel {
    chunks_per_sentence: usize,
    sentences: usize,
    produced: Arc<AtomicUsize>,
    delay: Option<std::time::Duration>,
    chunk_sizes_seen: Arc<Mutex<Vec<usize>>>,
}

impl DengjenModel for CountingStreamModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["sentence".to_string(); self.sentences]))
    }
    fn speak_batch(&self, _phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Err(DengjenError::OperationError(
            "not used by this test".to_string(),
        ))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
    fn supports_streaming_output(&self) -> bool {
        true
    }
    fn stream_synthesis(
        &self,
        _phonemes: String,
        chunk_size: usize,
        _chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        self.chunk_sizes_seen.lock().unwrap().push(chunk_size);
        let produced = Arc::clone(&self.produced);
        let n = self.chunks_per_sentence;
        let delay = self.delay;
        let iter = (0..n).map_while(move |_| {
            if let Some(delay) = delay {
                std::thread::sleep(delay);
            }
            if cancel_token.is_cancelled() {
                None
            } else {
                produced.fetch_add(1, Ordering::SeqCst);
                Some(Ok(AudioSamples::from(vec![0.0f32; 4])))
            }
        });
        Ok(Box::new(iter))
    }
}

#[test]
fn cancelling_mid_stream_stops_further_chunks() {
    let produced = Arc::new(AtomicUsize::new(0));
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CountingStreamModel {
        chunks_per_sentence: 1000,
        sentences: 5,
        produced: Arc::clone(&produced),
        delay: Some(std::time::Duration::from_millis(1)),
        chunk_sizes_seen: Arc::new(Mutex::new(Vec::new())),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let cancel_token = CancellationToken::new();
    let stream = synth
        .synthesize_streamed("irrelevant".to_string(), None, 10, 0, cancel_token.clone())
        .unwrap();

    let mut received = 0;
    for result in stream {
        let _ = result.unwrap();
        received += 1;
        if received == 3 {
            cancel_token.cancel();
        }
    }

    assert!(
        received < 100,
        "expected cancellation to truncate the stream promptly, got {received} chunks"
    );
    assert!(
        produced.load(Ordering::SeqCst) < 100,
        "expected production to stop promptly, produced {} chunks",
        produced.load(Ordering::SeqCst)
    );
}

#[test]
fn cancelling_stops_delivery_of_already_buffered_chunks() {
    // The producer runs ahead into an unbounded channel; without a consumer-side
    // cancellation check the iterator would keep draining everything already buffered.
    let produced = Arc::new(AtomicUsize::new(0));
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CountingStreamModel {
        chunks_per_sentence: 500,
        sentences: 3,
        produced: Arc::clone(&produced),
        delay: None,
        chunk_sizes_seen: Arc::new(Mutex::new(Vec::new())),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let cancel_token = CancellationToken::new();
    let mut stream = synth
        .synthesize_streamed("irrelevant".to_string(), None, 10, 0, cancel_token.clone())
        .unwrap();

    let mut received = 0;
    while received < 3 {
        let _ = stream
            .next()
            .expect("stream ended before 3 chunks")
            .unwrap();
        received += 1;
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while produced.load(Ordering::SeqCst) < 200 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let buffered_at_cancel = produced.load(Ordering::SeqCst);
    assert!(
            buffered_at_cancel >= 200,
            "test setup failed: producer only made {buffered_at_cancel} chunks, so nothing was buffered"
        );

    cancel_token.cancel();

    assert!(
        stream.next().is_none(),
        "consumer kept delivering buffered chunks after cancellation"
    );
    assert_eq!(received, 3);
}

#[test]
fn chunk_size_growth_stays_bounded_and_never_oscillates_across_many_sentences() {
    let produced = Arc::new(AtomicUsize::new(0));
    let chunk_sizes_seen = Arc::new(Mutex::new(Vec::new()));
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CountingStreamModel {
        chunks_per_sentence: 300,
        sentences: 20,
        produced: Arc::clone(&produced),
        delay: None,
        chunk_sizes_seen: Arc::clone(&chunk_sizes_seen),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let cancel_token = CancellationToken::new();
    let stream = synth
        .synthesize_streamed("irrelevant".to_string(), None, 72, 0, cancel_token)
        .unwrap();

    let mut received = 0;
    for result in stream {
        let _ = result.expect("stream must not error under bounded chunk_size growth");
        received += 1;
    }

    assert_eq!(
        received,
        300 * 20,
        "expected every produced chunk to be delivered without the stream aborting"
    );

    let seen = chunk_sizes_seen.lock().unwrap();
    assert_eq!(
        seen.len(),
        20,
        "expected one stream_synthesis call per sentence"
    );
    for &size in seen.iter() {
        assert!(
            size <= MAX_STREAM_CHUNK_SIZE,
            "chunk_size {size} exceeded MAX_STREAM_CHUNK_SIZE, growth is not bounded"
        );
    }
    assert_eq!(
        &seen[0..5],
        &[72, 144, 216, 288, 360],
        "expected the additive ramp for the first 5 sentences"
    );
    for &size in &seen[5..] {
        assert_eq!(
                size, 360,
                "growth must plateau at 5x base after the ramp cap, not continue growing or drop back down"
            );
    }
}

#[test]
fn some_output_config_processes_chunks_and_appends_silence_per_sentence() {
    let chunks_per_sentence = 3;
    let sentences = 2;
    let produced = Arc::new(AtomicUsize::new(0));
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CountingStreamModel {
        chunks_per_sentence,
        sentences,
        produced: Arc::clone(&produced),
        delay: None,
        chunk_sizes_seen: Arc::new(Mutex::new(Vec::new())),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let cancel_token = CancellationToken::new();
    let output_config = AudioOutputConfig {
        rate: None,
        volume: None,
        pitch: None,
        appended_silence_ms: Some(1000),
    };
    let stream = synth
        .synthesize_streamed(
            "irrelevant".to_string(),
            Some(output_config),
            10,
            0,
            cancel_token,
        )
        .unwrap();

    let chunks: Vec<AudioSamples> = stream.map(|result| result.unwrap()).collect();

    let group_size = chunks_per_sentence + 1;
    assert_eq!(
        chunks.len(),
        group_size * sentences,
        "expected {chunks_per_sentence} real chunks plus 1 appended-silence chunk per sentence"
    );

    for sentence_index in 0..sentences {
        let silence_position = sentence_index * group_size + chunks_per_sentence;
        let silence_chunk = &chunks[silence_position];
        assert_eq!(
            silence_chunk.len(),
            16000,
            "1000ms of appended silence @ 16000Hz must be 16000 samples"
        );
        let max_abs = silence_chunk
            .as_vec()
            .iter()
            .fold(0f32, |a, &b| a.max(b.abs()));
        assert_eq!(
            max_abs, 0.0,
            "appended silence chunk must contain only zeros"
        );
    }
}
