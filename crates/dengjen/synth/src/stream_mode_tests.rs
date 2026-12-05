use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct CannedSentenceModel {
    sentences: Vec<&'static str>,
    fail_on: Option<&'static str>,
}

impl DengjenModel for CannedSentenceModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(
            self.sentences
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        ))
    }
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .into_iter()
            .map(|ph| self.speak_one_sentence(ph))
            .collect()
    }
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        if self.fail_on == Some(phonemes.as_str()) {
            return Err(DengjenError::OperationError(format!(
                "synthesis failed for {phonemes}"
            )));
        }
        let n = phonemes.len();
        let samples = AudioSamples::from(vec![n as f32; n]);
        Ok(Audio::new(samples, 16000, None))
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
}

#[test]
fn shape_output_ramps_a_trimmed_tail_down_to_silence() {
    let provider = SpeechSynthesisTaskProvider {
        model: Arc::new(CannedSentenceModel {
            sentences: vec![],
            fail_on: None,
        }),
        text: String::new(),
        output_config: None,
    };
    let decay: Vec<f32> = (0..4000).map(|i| 0.5 * (1.0 - i as f32 / 4000.0)).collect();
    let shaped = provider
        .shape_output(Audio::new(AudioSamples::from(decay), 16000, None))
        .unwrap()
        .into_vec();
    assert_eq!(shaped.last(), Some(&0.0));
    let seam_step = shaped[shaped.len() - 2].abs();
    assert!(seam_step < 0.001, "tail still ends in a step: {seam_step}");
}

#[test]
fn batched_stream_yields_one_result_per_sentence_in_order() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc", "dddd", "e"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_batched(
            "irrelevant".to_string(),
            None,
            std::num::NonZeroUsize::new(2).unwrap(),
        )
        .unwrap()
        .collect();
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(
        lens,
        vec![1, 2, 3, 4, 1],
        "batched stream must preserve sentence order across group boundaries"
    );
}

#[test]
fn batched_stream_with_batch_size_covering_every_sentence_behaves_like_parallel() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_batched(
            "irrelevant".to_string(),
            None,
            std::num::NonZeroUsize::new(10).unwrap(),
        )
        .unwrap()
        .collect();
    assert_eq!(results.len(), 3);
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(lens, vec![1, 2, 3]);
}

#[test]
fn batched_stream_drains_cleanly_when_fewer_sentences_than_batch_size() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let mut stream = synth
        .synthesize_batched(
            "irrelevant".to_string(),
            None,
            std::num::NonZeroUsize::new(4).unwrap(),
        )
        .unwrap();
    let first = stream.next().unwrap().unwrap();
    assert_eq!(first.len(), 1);
    assert!(
        stream.next().is_none(),
        "stream must end after its one sentence, not pad to batch_size"
    );
}

#[test]
fn batched_stream_keeps_yielding_after_a_sentence_level_error_within_a_group() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc", "dddd"],
        fail_on: Some("bb"),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_batched(
            "irrelevant".to_string(),
            None,
            std::num::NonZeroUsize::new(2).unwrap(),
        )
        .unwrap()
        .collect();
    assert_eq!(results.len(), 4);
    assert!(results[0].is_ok());
    assert!(matches!(results[1], Err(DengjenError::OperationError(_))));
    assert!(
        results[2].is_ok(),
        "the second group must still run after the first group had an error"
    );
    assert!(results[3].is_ok());
}

struct CountingCanaryModel {
    sentences: Vec<&'static str>,
    calls: Arc<AtomicUsize>,
}

impl DengjenModel for CountingCanaryModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(
            self.sentences
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        ))
    }
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .into_iter()
            .map(|ph| self.speak_one_sentence(ph))
            .collect()
    }
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let n = phonemes.len();
        Ok(Audio::new(
            AudioSamples::from(vec![n as f32; n]),
            16000,
            None,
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
}

#[test]
fn batched_stream_does_not_synthesize_the_next_group_before_the_current_one_is_drained() {
    let calls = Arc::new(AtomicUsize::new(0));
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CountingCanaryModel {
        sentences: vec!["a", "b", "c", "d", "e", "f"],
        calls: calls.clone(),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let mut stream = synth
        .synthesize_batched(
            "irrelevant".to_string(),
            None,
            std::num::NonZeroUsize::new(2).unwrap(),
        )
        .unwrap();

    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "constructing the stream must not eagerly synthesize"
    );

    let _ = stream.next();
    assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "only the first group (batch_size=2) may be synthesized before its first chunk is consumed — not the whole request"
        );

    let _ = stream.next();
    assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "the second chunk of an already-computed group must come from the buffer, not trigger new synthesis"
        );

    let _ = stream.next();
    assert_eq!(
            calls.load(Ordering::SeqCst),
            4,
            "pulling past a drained group must synthesize exactly the next group, not the whole remainder"
        );
}

struct ThreadNameCapturingModel {
    names: std::sync::Arc<std::sync::Mutex<Vec<Option<String>>>>,
}

impl DengjenModel for ThreadNameCapturingModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["a".to_string(), "b".to_string()]))
    }
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .into_iter()
            .map(|p| self.speak_one_sentence(p))
            .collect()
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        self.names
            .lock()
            .unwrap()
            .push(std::thread::current().name().map(str::to_string));
        Ok(Audio::new(AudioSamples::from(vec![0.0f32]), 16000, None))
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
}

#[test]
fn parallel_stream_runs_inference_on_the_dedicated_synthesis_thread_pool() {
    let names = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(ThreadNameCapturingModel {
        names: names.clone(),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let _: Vec<_> = synth
        .synthesize_parallel("irrelevant".to_string(), None)
        .unwrap()
        .collect();

    let captured = names.lock().unwrap();
    assert_eq!(captured.len(), 2);
    for name in captured.iter() {
        assert!(
            name.as_deref()
                .is_some_and(|n| n.starts_with("dengjen_synth_")),
            "expected a dengjen_synth_ pool thread, got {name:?}"
        );
    }
}

#[test]
fn lazy_stream_yields_one_result_per_sentence_in_order() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_lazy("irrelevant".to_string(), None)
        .unwrap()
        .collect();
    assert_eq!(results.len(), 3);
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(
        lens,
        vec![1, 2, 3],
        "lazy stream must preserve sentence order"
    );
}

#[test]
fn lazy_stream_propagates_a_sentence_level_error() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: Some("bb"),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_lazy("irrelevant".to_string(), None)
        .unwrap()
        .collect();
    assert_eq!(results.len(), 3);
    assert!(results[0].is_ok());
    assert!(matches!(results[1], Err(DengjenError::OperationError(_))));
    assert!(results[2].is_ok());
}

#[test]
fn parallel_stream_yields_one_result_per_sentence_in_order() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_parallel("irrelevant".to_string(), None)
        .unwrap()
        .collect();
    assert_eq!(results.len(), 3);
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(
        lens,
        vec![1, 2, 3],
        "parallel stream must preserve sentence order in its results"
    );
}

#[test]
fn parallel_stream_propagates_a_sentence_level_error() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: Some("ccc"),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_parallel("irrelevant".to_string(), None)
        .unwrap()
        .collect();
    assert_eq!(results.len(), 3);
    assert_eq!(results.iter().filter(|r| r.is_err()).count(), 1);
}

#[test]
fn synthesize_samples_lazy_strips_audio_down_to_samples() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_samples("irrelevant".to_string(), None, StreamMode::Lazy)
        .unwrap()
        .collect();
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(
        lens,
        vec![1, 2],
        "lazy mode must yield one AudioSamples per sentence, in order"
    );
}

#[test]
fn synthesize_samples_parallel_strips_audio_down_to_samples() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_samples("irrelevant".to_string(), None, StreamMode::Parallel)
        .unwrap()
        .collect();
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(
        lens,
        vec![1, 2, 3],
        "parallel mode must preserve sentence order in its output"
    );
}

#[test]
fn synthesize_samples_batched_strips_audio_down_to_samples() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb", "ccc"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_samples(
            "irrelevant".to_string(),
            None,
            StreamMode::Batched {
                batch_size: std::num::NonZeroUsize::new(2).unwrap(),
            },
        )
        .unwrap()
        .collect();
    let lens: Vec<usize> = results.into_iter().map(|r| r.unwrap().len()).collect();
    assert_eq!(
        lens,
        vec![1, 2, 3],
        "batched mode must preserve sentence order in its output"
    );
}

#[test]
fn synthesize_samples_propagates_a_sentence_level_error() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a", "bb"],
        fail_on: Some("bb"),
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_samples("irrelevant".to_string(), None, StreamMode::Lazy)
        .unwrap()
        .collect();
    assert!(results[0].is_ok());
    assert!(results[1].is_err());
}

#[test]
fn synthesize_samples_realtime_routes_through_synthesize_streamed() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(CannedSentenceModel {
        sentences: vec!["a"],
        fail_on: None,
    });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let mut stream = synth
        .synthesize_samples(
            "irrelevant".to_string(),
            None,
            StreamMode::Realtime {
                chunk_size: 10,
                chunk_padding: 0,
                cancel_token: CancellationToken::new(),
            },
        )
        .unwrap();
    // CannedSentenceModel doesn't implement stream_synthesis, so DengjenModel's default
    // impl surfaces UnsupportedOperation — this is what proves the Realtime arm actually
    // dispatched to synthesize_streamed rather than silently no-op'ing.
    let first = stream.next().unwrap();
    assert!(matches!(first, Err(DengjenError::UnsupportedOperation(_))));
}

struct TrailingSilenceModel;

impl DengjenModel for TrailingSilenceModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["one".to_string()]))
    }
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .into_iter()
            .map(|ph| self.speak_one_sentence(ph))
            .collect()
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        let samples = AudioSamples::from(vec![0.8, -0.6, 0.9, 0.01, -0.005, 0.0]);
        Ok(Audio::new(samples, 16000, None))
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
}

#[test]
fn shape_output_trims_the_models_trailing_near_silence_even_without_an_output_config() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(TrailingSilenceModel);
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let results: Vec<_> = synth
        .synthesize_lazy("irrelevant".to_string(), None)
        .unwrap()
        .collect();
    assert_eq!(results.len(), 1);
    let audio = results.into_iter().next().unwrap().unwrap();
    let samples = audio.into_vec();
    assert_eq!(samples.len(), 3, "the 0.01/-0.005/0.0 tail is trimmed");
    assert_eq!(samples.last(), Some(&0.0));
}

#[test]
fn shape_output_trims_the_models_tail_before_appending_configured_silence() {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(TrailingSilenceModel);
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    let output_config = Some(AudioOutputConfig {
        rate: None,
        volume: None,
        pitch: None,
        appended_silence_ms: Some(1),
    });
    let results: Vec<_> = synth
        .synthesize_lazy("irrelevant".to_string(), output_config)
        .unwrap()
        .collect();
    let audio = results.into_iter().next().unwrap().unwrap();
    // 3 samples survive trimming; 16 is 1ms of requested silence at 16kHz.
    assert_eq!(audio.len(), 3 + 16);
}
