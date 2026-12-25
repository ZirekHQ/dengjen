//! Shared helpers for the libdengjen integration tests.
#![allow(dead_code)]

pub use dengjen_tts::DengjenSpeechSynthesizer;
pub use dengjen_tts_core::{
    Audio, AudioSamples, AudioStreamIterator, CancellationToken, DengjenError, DengjenModel,
    DengjenResult, Phonemes, SynthesisConfig,
};
pub use ffi_support::{ExternError, FfiStr};
pub use libdengjen::*;
pub use std::ffi::{c_char, c_void};
pub use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(20);

/// Leaks `value` for the whole process and keeps it reachable, so LeakSanitizer accepts it.
pub fn leak_kept<T: Send + Sync + 'static>(value: T) -> &'static T {
    static KEPT: Mutex<Vec<&'static (dyn std::any::Any + Send + Sync)>> = Mutex::new(Vec::new());
    let leaked: &'static T = Box::leak(Box::new(value));
    KEPT.lock().unwrap().push(leaked);
    leaked
}

/// Wraps a synthesizer into a voice handle.
pub fn register(synth: DengjenSpeechSynthesizer) -> *mut DengjenVoice {
    libdengjen::testing::register_synthesizer(synth)
}

/// `struct_size` of the first `SynthesisParams` layout.
pub fn v1_size() -> u32 {
    (std::mem::offset_of!(SynthesisParams, user_data) + std::mem::size_of::<*mut c_void>()) as u32
}

#[derive(Clone, Copy, Debug)]
pub enum Script {
    /// One 160-sample chunk of 0.1 at 16 kHz per sentence.
    Speak,
    /// `speak_one_sentence` panics.
    Panic,
    /// Streams `chunks` chunks, sleeping `sleep_ms` before each. The only script for which
    /// `supports_streaming_output` returns true.
    Stream { chunks: usize, sleep_ms: u64 },
    /// `speak_one_sentence` returns `error_of(kind)`: kinds 0 to 4 give distinct variants, and
    /// 5 and above give `OperationError`.
    FailSpeak(u8),
    /// `phonemize_text` returns this error kind.
    FailPhonemize(u8),
    /// Records its id in `Gate::order`, then waits until `Gate::released` is set.
    Gate(&'static Gate),
    /// Two sentences: the first speaks like `Speak`, the second panics.
    PanicOnSecondSentence,
}

#[derive(Debug)]
pub struct Gate {
    pub id: usize,
    pub order: &'static Mutex<Vec<usize>>,
    pub released: AtomicBool,
}

impl Gate {
    pub fn leak(id: usize, order: &'static Mutex<Vec<usize>>) -> &'static Gate {
        leak_kept(Gate {
            id,
            order,
            released: AtomicBool::new(false),
        })
    }
    fn pass(&self) {
        self.order.lock().unwrap().push(self.id);
        let deadline = Instant::now() + TIMEOUT;
        while !self.released.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

pub fn error_of(kind: u8) -> DengjenError {
    let message = format!("scripted failure {kind}");
    match kind {
        0 => DengjenError::FailedToLoadResource(message),
        1 => DengjenError::PhonemizationError(message),
        2 => DengjenError::InferenceError(message),
        3 => DengjenError::InvalidConfiguration(message),
        4 => DengjenError::UnsupportedOperation(message),
        _ => DengjenError::OperationError(message),
    }
}

pub struct ScriptedModel {
    pub script: Script,
    pub fallback: Mutex<Option<SynthesisConfig>>,
}

impl DengjenModel for ScriptedModel {
    fn audio_output_info(&self) -> DengjenResult<dengjen_tts_core::AudioInfo> {
        Ok(dengjen_tts_core::AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        match self.script {
            Script::FailPhonemize(kind) => Err(error_of(kind)),
            Script::PanicOnSecondSentence => {
                Ok(Phonemes::from(vec!["a".to_string(), "b".to_string()]))
            }
            _ => Ok(Phonemes::from(vec!["a".to_string()])),
        }
    }
    fn speak_batch(&self, batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        batches
            .into_iter()
            .map(|phonemes| self.speak_one_sentence(phonemes))
            .collect()
    }
    fn speak_one_sentence(&self, phonemes: String) -> dengjen_tts_core::DengjenAudioResult {
        match self.script {
            Script::Panic => panic!("scripted model panic"),
            Script::PanicOnSecondSentence if phonemes == "b" => panic!("scripted model panic"),
            Script::FailSpeak(kind) => Err(error_of(kind)),
            Script::Gate(gate) => {
                gate.pass();
                Ok(Audio::new(AudioSamples::from(vec![0.1; 160]), 16000, None))
            }
            _ => Ok(Audio::new(AudioSamples::from(vec![0.1; 160]), 16000, None)),
        }
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(self.fallback.lock().unwrap().clone())
    }
    fn set_fallback_synthesis_config(&self, config: &SynthesisConfig) -> DengjenResult<()> {
        *self.fallback.lock().unwrap() = Some(config.clone());
        Ok(())
    }
    fn supports_streaming_output(&self) -> bool {
        matches!(self.script, Script::Stream { .. })
    }
    fn stream_synthesis(
        &self,
        _phonemes: String,
        _chunk_size: usize,
        _chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        let Script::Stream { chunks, sleep_ms } = self.script else {
            return Err(DengjenError::UnsupportedOperation("no stream".into()));
        };
        Ok(Box::new((0..chunks).map_while(move |_| {
            if cancel_token.is_cancelled() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(sleep_ms));
            Some(Ok(AudioSamples::from(vec![0.1; 160])))
        })))
    }
}

pub fn synth_with(model: ScriptedModel) -> DengjenSpeechSynthesizer {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(model);
    DengjenSpeechSynthesizer::new(model).unwrap()
}

pub fn voice_with(script: Script) -> *mut DengjenVoice {
    register(synth_with(ScriptedModel {
        script,
        fallback: Mutex::new(None),
    }))
}

/// One recorded callback event: type, error code, payload bytes.
pub type Recorded = (i32, i32, Vec<u8>);

pub struct EventLog {
    pub entries: Mutex<Vec<Recorded>>,
    /// The callback returns 1 (stop) once this many events have been recorded.
    pub stop_after: AtomicUsize,
}

impl EventLog {
    pub fn leak() -> &'static EventLog {
        leak_kept(EventLog {
            entries: Mutex::new(Vec::new()),
            stop_after: AtomicUsize::new(usize::MAX),
        })
    }
    pub fn types(&self) -> Vec<i32> {
        self.entries.lock().unwrap().iter().map(|e| e.0).collect()
    }
    pub fn count(&self, event_type: i32) -> usize {
        self.types().iter().filter(|t| **t == event_type).count()
    }
    pub fn wait_for(&self, event_type: i32, at_least: usize) -> bool {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            if self.count(event_type) >= at_least {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }
    pub fn speech(&self) -> Vec<Vec<u8>> {
        let entries = self.entries.lock().unwrap();
        entries
            .iter()
            .filter(|e| e.0 == synth_event::SYNTH_EVENT_SPEECH)
            .map(|e| e.2.clone())
            .collect()
    }
    pub fn error_codes(&self) -> Vec<i32> {
        let entries = self.entries.lock().unwrap();
        entries
            .iter()
            .filter(|e| e.0 == synth_event::SYNTH_EVENT_ERROR)
            .map(|e| e.1)
            .collect()
    }
}

pub extern "C" fn record_event(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    // SAFETY: every test passes a leaked `&'static EventLog` as `user_data`.
    let log = unsafe { &*(user_data as *const EventLog) };
    let code = if event.error_ptr.is_null() {
        0
    } else {
        // SAFETY: a non-null `error_ptr` is valid until `libdengjenFreeSynthesisEvent`.
        unsafe { &*event.error_ptr }.get_code().code()
    };
    let data = if event.len > 0 {
        // SAFETY: `data` points at `len` bytes owned by the event until it is freed below.
        unsafe { std::slice::from_raw_parts(event.data, event.len as usize) }.to_vec()
    } else {
        Vec::new()
    };
    let recorded = {
        let mut entries = log.entries.lock().unwrap();
        entries.push((event.event_type, code, data));
        entries.len()
    };
    // SAFETY: `event` was handed to this callback by the code under test and is freed once.
    unsafe { libdengjenFreeSynthesisEvent(event) };
    u8::from(recorded >= log.stop_after.load(Ordering::SeqCst))
}

pub fn params(mode: i32, nonblocking: u8, log: &'static EventLog) -> SynthesisParams {
    SynthesisParams {
        struct_size: v1_size(),
        mode,
        rate: 50,
        volume: 100,
        pitch: 50,
        appended_silence_ms: 0,
        callback: Some(record_event),
        nonblocking,
        user_data: (log as *const EventLog).cast_mut().cast(),
    }
}

/// Consumes an error slot into `(code, message)`.
pub fn take(error: ExternError) -> (i32, String) {
    let code = error.get_code().code();
    let message = error.get_message().as_opt_str().unwrap_or("").to_owned();
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    (code, message)
}

pub fn speak_c(
    voice: *mut DengjenVoice,
    text: *const c_char,
    params: &SynthesisParams,
) -> (i32, String) {
    let mut error = ExternError::default();
    // SAFETY: the caller passes a live voice or null, a NUL-terminated or null text, and a
    // `SynthesisParams` that outlives the call.
    unsafe { libdengjenSpeak(voice, FfiStr::from_raw(text), params, &mut error) };
    take(error)
}

pub fn speak(voice: *mut DengjenVoice, params: &SynthesisParams) -> (i32, String) {
    speak_c(voice, c"hello".as_ptr(), params)
}

pub fn unload(voice: *mut DengjenVoice) {
    libdengjenUnloadDengjenVoice(voice);
}

pub fn cancel(voice: *mut DengjenVoice) -> (i32, String) {
    let mut error = ExternError::default();
    // SAFETY: `voice` is live or null.
    unsafe { libdengjenCancel(voice, &mut error) };
    take(error)
}

/// Layout twin of `PiperSynthConfig`, whose fields are private.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiperConfigView {
    pub speaker: u32,
    pub length_scale: f32,
    pub noise_scale: f32,
    pub noise_w: f32,
}

pub fn piper_config(view: PiperConfigView) -> PiperSynthConfig {
    // SAFETY: both are `repr(C)` with the same four fields in the same order.
    unsafe { std::mem::transmute::<PiperConfigView, PiperSynthConfig>(view) }
}

pub fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Runs `work` on a thread and fails if it does not return within `TIMEOUT`.
pub fn within_deadline<T: Send + 'static>(
    what: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(work());
    });
    result
        .recv_timeout(TIMEOUT)
        .unwrap_or_else(|_| panic!("deadlock or hang in {what}"))
}

/// `SynthesisParams` pointer holder that can cross threads in tests.
pub struct SendPtr<T>(pub *mut T);
// SAFETY: tests move live voice handles between threads on purpose.
unsafe impl<T> Send for SendPtr<T> {}

/// A SPEECH event carries raw little-endian 16-bit PCM (no RIFF header).
pub fn assert_pcm(bytes: &[u8], samples: usize) {
    assert_eq!(bytes.len(), 2 * samples, "pcm length");
    assert_eq!(&bytes[0..4], &[255, 15, 255, 15]);
}

/// Asserts `bytes` is a mono 16-bit WAV file at `rate` Hz, `total_len` bytes long.
pub fn assert_wav(bytes: &[u8], rate: u32, total_len: usize) {
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 1, "channels");
    assert_eq!(
        u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
        rate,
        "sample rate"
    );
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16, "bits");
    assert_eq!(bytes.len(), total_len, "total length");
}
