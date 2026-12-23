//! One deterministic, configurable fake model plus the helpers every topic file shares.
// Each test file uses a different subset of these helpers.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub use dengjen_tts::{
    Audio, AudioInfo, AudioOutputConfig, AudioSamples, AudioStreamIterator, CancellationToken,
    DengjenAudioResult, DengjenError, DengjenModel, DengjenResult, DengjenSpeechSynthesizer,
    Phonemes, SynthesisConfig,
};

pub const TIMEOUT: Duration = Duration::from_secs(30);

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A one-way latch. `wait` fails (returns false) after `TIMEOUT` instead of hanging.
#[derive(Default)]
pub struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn open(&self) {
        *lock(&self.open) = true;
        self.cv.notify_all();
    }

    pub fn is_open(&self) -> bool {
        *lock(&self.open)
    }

    pub fn wait(&self) -> bool {
        let guard = lock(&self.open);
        let waited = self.cv.wait_timeout_while(guard, TIMEOUT, |open| !*open);
        *waited.unwrap_or_else(|poisoned| poisoned.into_inner()).0
    }
}

/// Blocks each caller until `needed` callers have arrived: proves they ran concurrently.
pub struct Rendezvous {
    needed: usize,
    arrived: Mutex<usize>,
    cv: Condvar,
}

impl Rendezvous {
    pub fn new(needed: usize) -> Arc<Self> {
        Arc::new(Self {
            needed,
            arrived: Mutex::new(0),
            cv: Condvar::new(),
        })
    }

    pub fn arrive(&self) -> bool {
        let mut count = lock(&self.arrived);
        *count += 1;
        self.cv.notify_all();
        let waited = self
            .cv
            .wait_timeout_while(count, TIMEOUT, |n| *n < self.needed);
        *waited.unwrap_or_else(|poisoned| poisoned.into_inner()).0 >= self.needed
    }
}

#[derive(Clone)]
pub enum Panic {
    Str(&'static str),
    Text(String),
    Other,
}

impl Panic {
    pub fn fire(&self) -> ! {
        match self {
            Panic::Str(text) => std::panic::panic_any(*text),
            Panic::Text(text) => std::panic::panic_any(text.clone()),
            Panic::Other => std::panic::panic_any(42_i32),
        }
    }
}

#[derive(Clone)]
pub enum Chunk {
    Audio(Vec<f32>),
    Fail(String),
    Panic(Panic),
}

#[derive(Clone)]
pub struct Sentence {
    pub one_shot: Result<Vec<f32>, String>,
    pub chunks: Vec<Chunk>,
    pub start_error: Option<String>,
    pub start_panic: Option<Panic>,
}

impl Sentence {
    pub fn audio(samples: Vec<f32>) -> Self {
        Self::chunks_of(samples.clone(), samples.len().max(1))
    }

    pub fn chunks_of(samples: Vec<f32>, size: usize) -> Self {
        let chunks = samples
            .chunks(size.max(1))
            .map(|c| Chunk::Audio(c.to_vec()))
            .collect();
        Self {
            one_shot: Ok(samples),
            chunks,
            start_error: None,
            start_panic: None,
        }
    }

    pub fn parts(parts: Vec<Vec<f32>>) -> Self {
        let whole = parts.concat();
        let chunks = parts.into_iter().map(Chunk::Audio).collect();
        Self {
            one_shot: Ok(whole),
            chunks,
            start_error: None,
            start_panic: None,
        }
    }

    pub fn failing(message: &str) -> Self {
        Self {
            one_shot: Err(message.to_string()),
            chunks: Vec::new(),
            start_error: None,
            start_panic: None,
        }
    }

    pub fn with_chunks(mut self, chunks: Vec<Chunk>) -> Self {
        self.chunks = chunks;
        self
    }

    pub fn with_start_error(mut self, message: &str) -> Self {
        self.start_error = Some(message.to_string());
        self
    }

    pub fn with_start_panic(mut self, panic: Panic) -> Self {
        self.start_panic = Some(panic);
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Phonemize(String),
    Speak(String),
    Batch(Vec<String>),
    Stream {
        phonemes: String,
        chunk_size: usize,
        padding: usize,
    },
    Produced {
        sentence: usize,
        chunk: usize,
    },
    Interrupt,
    SetFallback,
}

#[derive(Default)]
pub struct State {
    calls: Mutex<Vec<Call>>,
    threads: Mutex<Vec<Option<String>>>,
    tokens: Mutex<Vec<CancellationToken>>,
    /// Opens when the model is dropped, i.e. when no producer holds it any more.
    pub model_dropped: Gate,
}

impl State {
    fn push(&self, call: Call) {
        lock(&self.calls).push(call);
    }

    pub fn calls(&self) -> Vec<Call> {
        lock(&self.calls).clone()
    }

    pub fn speaks(&self) -> Vec<String> {
        let pick = |c: Call| {
            if let Call::Speak(p) = c {
                Some(p)
            } else {
                None
            }
        };
        self.calls().into_iter().filter_map(pick).collect()
    }

    pub fn streams(&self) -> Vec<(String, usize, usize)> {
        let pick = |c: Call| match c {
            Call::Stream {
                phonemes,
                chunk_size,
                padding,
            } => Some((phonemes, chunk_size, padding)),
            _ => None,
        };
        self.calls().into_iter().filter_map(pick).collect()
    }

    pub fn chunk_sizes(&self) -> Vec<usize> {
        self.streams()
            .into_iter()
            .map(|(_, size, _)| size)
            .collect()
    }

    pub fn produced(&self) -> Vec<(usize, usize)> {
        let pick = |c: Call| match c {
            Call::Produced { sentence, chunk } => Some((sentence, chunk)),
            _ => None,
        };
        self.calls().into_iter().filter_map(pick).collect()
    }

    pub fn thread_names(&self) -> Vec<Option<String>> {
        lock(&self.threads).clone()
    }

    pub fn tokens(&self) -> Vec<CancellationToken> {
        lock(&self.tokens).clone()
    }
}

pub struct Fake {
    pub sentences: Vec<Sentence>,
    pub rate: usize,
    pub channels: usize,
    pub phonemize_error: Option<String>,
    pub info_error: Option<String>,
    /// The model waits on this gate before it produces chunk `.1` of sentence `.0`.
    pub hold: HashMap<(usize, usize), Arc<Gate>>,
    /// Opens when the model starts producing chunk `.1` of sentence `.0`.
    pub reached: HashMap<(usize, usize), Arc<Gate>>,
    /// Opens when the chunk iterator of the sentence is dropped.
    pub dropped: HashMap<usize, Arc<Gate>>,
    pub rendezvous: HashMap<usize, Arc<Rendezvous>>,
    pub speakers: HashMap<i64, String>,
    pub interrupt_result: bool,
    pub streaming: bool,
    pub state: Arc<State>,
}

fn sentence_index(phonemes: &str) -> usize {
    phonemes
        .trim_start_matches('s')
        .parse()
        .unwrap_or(usize::MAX)
}

impl Fake {
    pub fn new(sentences: Vec<Sentence>) -> Self {
        Self {
            sentences,
            rate: 22050,
            channels: 1,
            phonemize_error: None,
            info_error: None,
            hold: HashMap::new(),
            reached: HashMap::new(),
            dropped: HashMap::new(),
            rendezvous: HashMap::new(),
            speakers: HashMap::new(),
            interrupt_result: false,
            streaming: true,
            state: Arc::new(State::default()),
        }
    }

    pub fn with_format(mut self, rate: usize, channels: usize) -> Self {
        self.rate = rate;
        self.channels = channels;
        self
    }

    pub fn synth(self) -> (DengjenSpeechSynthesizer, Arc<State>) {
        let state = Arc::clone(&self.state);
        let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(self);
        (
            DengjenSpeechSynthesizer::new(model).expect("synthesizer"),
            state,
        )
    }

    pub fn model(self) -> (Arc<dyn DengjenModel + Send + Sync>, Arc<State>) {
        let state = Arc::clone(&self.state);
        (Arc::new(self), state)
    }

    fn info(&self) -> AudioInfo {
        AudioInfo {
            sample_rate: self.rate,
            num_channels: self.channels,
            sample_width: 2,
        }
    }

    fn one_shot_audio(&self, phonemes: &str) -> DengjenAudioResult {
        match self
            .sentences
            .get(sentence_index(phonemes))
            .map(|s| s.one_shot.clone())
        {
            Some(Ok(samples)) => Ok(Audio {
                samples: AudioSamples::new(samples),
                info: self.info(),
                inference_ms: None,
            }),
            Some(Err(message)) => Err(DengjenError::InferenceError(message)),
            None => Err(DengjenError::InferenceError("unknown sentence".to_string())),
        }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.state.model_dropped.open();
    }
}

impl DengjenModel for Fake {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        match &self.info_error {
            Some(message) => Err(DengjenError::OperationError(message.clone())),
            None => Ok(self.info()),
        }
    }

    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        self.state.push(Call::Phonemize(text.to_string()));
        tracing::debug!("fake_phonemize");
        if let Some(message) = &self.phonemize_error {
            return Err(DengjenError::PhonemizationError(message.clone()));
        }
        Ok(Phonemes::from(
            (0..self.sentences.len())
                .map(|i| format!("s{i}"))
                .collect::<Vec<_>>(),
        ))
    }

    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        self.state.push(Call::Batch(phoneme_batches.clone()));
        phoneme_batches
            .iter()
            .map(|p| self.one_shot_audio(p))
            .collect()
    }

    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.state.push(Call::Speak(phonemes.clone()));
        lock(&self.state.threads).push(std::thread::current().name().map(str::to_owned));
        tracing::debug!(phonemes = %phonemes, "fake_speak");
        if let Some(rendezvous) = self.rendezvous.get(&sentence_index(&phonemes)) {
            if !rendezvous.arrive() {
                return Err(DengjenError::OperationError(
                    "rendezvous timed out".to_string(),
                ));
            }
        }
        self.one_shot_audio(&phonemes)
    }

    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(SynthesisConfig::default()))
    }

    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }

    fn set_fallback_synthesis_config(&self, _config: &SynthesisConfig) -> DengjenResult<()> {
        self.state.push(Call::SetFallback);
        Ok(())
    }

    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(Some("xx-FAKE".to_string()))
    }

    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }

    fn properties(&self) -> DengjenResult<HashMap<String, String>> {
        Ok(HashMap::from([("kind".to_string(), "fake".to_string())]))
    }

    fn supports_streaming_output(&self) -> bool {
        self.streaming
    }

    fn interrupt(&self) -> bool {
        self.state.push(Call::Interrupt);
        self.interrupt_result
    }

    fn stream_synthesis(
        &self,
        phonemes: String,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        let index = sentence_index(&phonemes);
        let padding = chunk_padding;
        self.state.push(Call::Stream {
            phonemes,
            chunk_size,
            padding,
        });
        lock(&self.state.tokens).push(cancel_token);
        if !self.streaming {
            return Err(DengjenError::UnsupportedOperation(
                "Streaming synthesis is not supported for this model".to_string(),
            ));
        }
        let Some(spec) = self.sentences.get(index) else {
            return Err(DengjenError::InferenceError("unknown sentence".to_string()));
        };
        if let Some(panic) = &spec.start_panic {
            panic.fire();
        }
        if let Some(message) = &spec.start_error {
            return Err(DengjenError::InferenceError(message.clone()));
        }
        Ok(Box::new(self.chunks(index, spec)))
    }
}

struct Chunks {
    state: Arc<State>,
    sentence: usize,
    chunks: Vec<Chunk>,
    next: usize,
    hold: HashMap<usize, Arc<Gate>>,
    reached: HashMap<usize, Arc<Gate>>,
    dropped: Option<Arc<Gate>>,
}

impl Fake {
    fn chunks(&self, sentence: usize, spec: &Sentence) -> Chunks {
        let for_sentence = |map: &HashMap<(usize, usize), Arc<Gate>>| {
            map.iter()
                .filter(|((s, _), _)| *s == sentence)
                .map(|((_, c), gate)| (*c, Arc::clone(gate)))
                .collect()
        };
        Chunks {
            state: Arc::clone(&self.state),
            sentence,
            chunks: spec.chunks.clone(),
            next: 0,
            hold: for_sentence(&self.hold),
            reached: for_sentence(&self.reached),
            dropped: self.dropped.get(&sentence).cloned(),
        }
    }
}

impl Drop for Chunks {
    fn drop(&mut self) {
        if let Some(gate) = &self.dropped {
            gate.open();
        }
    }
}

impl Iterator for Chunks {
    type Item = DengjenResult<AudioSamples>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.next;
        let chunk = self.chunks.get(index)?.clone();
        self.next += 1;
        if let Some(gate) = self.reached.get(&index) {
            gate.open();
        }
        if let Some(gate) = self.hold.get(&index) {
            if !gate.wait() {
                return Some(Err(DengjenError::OperationError(
                    "hold gate timed out".to_string(),
                )));
            }
        }
        self.state.push(Call::Produced {
            sentence: self.sentence,
            chunk: index,
        });
        match chunk {
            Chunk::Audio(samples) => Some(Ok(AudioSamples::new(samples))),
            Chunk::Fail(message) => Some(Err(DengjenError::InferenceError(message))),
            Chunk::Panic(panic) => panic.fire(),
        }
    }
}

// ---- signals -------------------------------------------------------------------------------

pub fn loud(n: usize) -> Vec<f32> {
    vec![0.5; n]
}

pub fn quiet(n: usize) -> Vec<f32> {
    vec![0.001; n]
}

pub fn sine(n: usize, rate: usize) -> Vec<f32> {
    let step = 200.0 * std::f32::consts::TAU / rate as f32;
    (0..n).map(|i| 0.5 * (i as f32 * step).sin()).collect()
}

pub fn single(samples: Vec<f32>, rate: usize, channels: usize) -> DengjenSpeechSynthesizer {
    Fake::new(vec![Sentence::audio(samples)])
        .with_format(rate, channels)
        .synth()
        .0
}

/// An independent restatement of the shaping: trim whole quiet frames (|x| <= 0.015 or
/// non-finite), then fade the last `rate * 5 / 1000 * channels` samples one sample at a time.
pub fn shaped(samples: &[f32], rate: usize, channels: usize) -> Vec<f32> {
    let width = channels.max(1);
    let audible = |s: &f32| s.is_finite() && s.abs() > 0.015;
    let frames = samples
        .chunks_exact(width)
        .rposition(|frame| frame.iter().any(audible))
        .map_or(0, |last| last + 1);
    let mut out = samples[..frames * width].to_vec();
    let fade = (rate * 5 / 1000 * channels).min(out.len());
    let end = out.len();
    for p in 0..fade {
        let gain = (p as f32 / fade as f32 * std::f32::consts::PI / 2.0).sin();
        let sample = out[end - 1 - p];
        out[end - 1 - p] = if sample.is_finite() {
            sample * gain
        } else {
            0.0
        };
    }
    out
}

/// The independent oracle for every rate, volume and pitch expectation.
pub fn sonic(
    input: &[f32],
    rate: u32,
    channels: u32,
    speed: f32,
    volume: f32,
    pitch: f32,
) -> Vec<f32> {
    let mut stream = dengjen_audio_ops::SonicStream::new(rate, channels).expect("sonic stream");
    stream.set_speed(speed);
    stream.set_volume(volume);
    stream.set_pitch(pitch);
    stream.write_f32(input);
    stream.flush();
    let frames = stream.available_frames();
    stream.read_f32(frames)
}

pub fn assert_close(actual: &[f32], expected: &[f32], tolerance: f32) {
    assert_eq!(actual.len(), expected.len(), "length differs");
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (a - e).abs() <= tolerance,
            "sample {i}: got {a}, expected {e}"
        );
    }
}

// ---- configs and stream runners --------------------------------------------------------------

pub fn cfg(
    rate: Option<u8>,
    volume: Option<u8>,
    pitch: Option<u8>,
    silence_ms: Option<u32>,
) -> Option<AudioOutputConfig> {
    Some(AudioOutputConfig {
        rate,
        volume,
        pitch,
        appended_silence_ms: silence_ms,
    })
}

pub fn neutral() -> Option<AudioOutputConfig> {
    cfg(None, None, None, None)
}

pub type Items = Vec<DengjenResult<Vec<f32>>>;

pub fn lazy(s: &DengjenSpeechSynthesizer, config: Option<AudioOutputConfig>) -> Items {
    let stream = s
        .synthesize_lazy("text".to_string(), config)
        .expect("lazy stream");
    stream.map(|r| r.map(Audio::into_vec)).collect()
}

pub fn parallel(s: &DengjenSpeechSynthesizer, config: Option<AudioOutputConfig>) -> Items {
    let stream = s
        .synthesize_parallel("text".to_string(), config)
        .expect("parallel stream");
    stream.map(|r| r.map(Audio::into_vec)).collect()
}

pub fn batched(
    s: &DengjenSpeechSynthesizer,
    config: Option<AudioOutputConfig>,
    size: usize,
) -> Items {
    let size = std::num::NonZeroUsize::new(size).expect("non-zero batch size");
    let stream = s
        .synthesize_batched("text".to_string(), config, size)
        .expect("batched stream");
    stream.map(|r| r.map(Audio::into_vec)).collect()
}

pub fn realtime(
    s: &DengjenSpeechSynthesizer,
    config: Option<AudioOutputConfig>,
    chunk: usize,
) -> Items {
    let token = CancellationToken::new();
    let stream = s.synthesize_streamed("text".to_string(), config, chunk, 0, token);
    stream
        .expect("realtime stream")
        .map(|r| r.map(AudioSamples::into_vec))
        .collect()
}

pub fn expect_err<T>(result: DengjenResult<T>) -> DengjenError {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected an error"),
    }
}

/// Concatenated samples of every item; panics on an error item.
pub fn flat(items: &Items) -> Vec<f32> {
    let mut all = Vec::new();
    for item in items {
        match item {
            Ok(samples) => all.extend_from_slice(samples),
            Err(error) => panic!("unexpected error item: {error}"),
        }
    }
    all
}

pub fn before_first_err(items: &Items) -> Vec<f32> {
    let ok = items.iter().map_while(|item| item.as_ref().ok());
    ok.flat_map(|samples| samples.iter().copied()).collect()
}

pub fn first_err(items: &Items) -> Option<&DengjenError> {
    items.iter().find_map(|item| item.as_ref().err())
}

pub fn err_count(items: &Items) -> usize {
    items.iter().filter(|item| item.is_err()).count()
}

/// Reads a stream on its own thread so a hung stream fails the test instead of hanging it.
pub struct Pump {
    rx: mpsc::Receiver<Option<DengjenResult<Vec<f32>>>>,
}

pub fn pump<I>(stream: I) -> Pump
where
    I: Iterator<Item = DengjenResult<AudioSamples>> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for item in stream {
            if tx.send(Some(item.map(AudioSamples::into_vec))).is_err() {
                return;
            }
        }
        let _ = tx.send(None);
    });
    Pump { rx }
}

impl Pump {
    pub fn next(&self) -> Option<DengjenResult<Vec<f32>>> {
        match self.rx.recv_timeout(TIMEOUT) {
            Ok(item) => item,
            Err(_) => panic!("timed out waiting for the next stream item"),
        }
    }
}
