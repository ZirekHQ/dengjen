use super::*;
use dengjen_tts_core::{Audio, AudioInfo, AudioStreamIterator, Phonemes, SynthesisConfig};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum Script {
    Speak,
    PanicOnSpeak,
    SlowStream,
}

struct ScriptedModel {
    script: Script,
}

const SLOW_STREAM_CHUNKS: usize = 2000;

impl DengjenModel for ScriptedModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 16000,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["a".to_string()]))
    }
    fn speak_batch(&self, batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        batches
            .into_iter()
            .map(|phonemes| self.speak_one_sentence(phonemes))
            .collect()
    }
    fn speak_one_sentence(&self, _phonemes: String) -> dengjen_tts_core::DengjenAudioResult {
        if matches!(self.script, Script::PanicOnSpeak) {
            panic!("scripted model panic");
        }
        Ok(Audio::new(AudioSamples::from(vec![0.1; 160]), 16000, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _config: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
    fn supports_streaming_output(&self) -> bool {
        matches!(self.script, Script::SlowStream)
    }
    fn stream_synthesis(
        &self,
        _phonemes: String,
        _chunk_size: usize,
        _chunk_padding: usize,
        _cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        Ok(Box::new((0..SLOW_STREAM_CHUNKS).map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            Ok(AudioSamples::from(vec![0.1; 160]))
        })))
    }
}

struct EventLog {
    entries: Mutex<Vec<(i32, i32, ThreadId)>>,
}

impl EventLog {
    const fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    fn count(&self, event_type: i32) -> usize {
        let entries = self.entries.lock().unwrap();
        entries.iter().filter(|e| e.0 == event_type).count()
    }

    fn wait_for(&self, event_type: i32, at_least: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self.count(event_type) >= at_least {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

extern "C" fn record_event(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    // SAFETY: every test here passes a `&'static EventLog` as `user_data`.
    let log = unsafe { &*(user_data as *const EventLog) };
    let code = if event.error_ptr.is_null() {
        0
    } else {
        // SAFETY: a non-null `error_ptr` was produced by `SynthesisEvent::with_error`
        // and stays valid until `libdengjenFreeSynthesisEvent` below.
        unsafe { &*event.error_ptr }.get_code().code()
    };
    log.entries
        .lock()
        .unwrap()
        .push((event.event_type, code, std::thread::current().id()));
    // SAFETY: `event` was handed to this callback by the code under test and is freed once.
    unsafe { libdengjenFreeSynthesisEvent(event) };
    0
}

fn voice_with(script: Script) -> *mut DengjenVoice {
    let model: Arc<dyn DengjenModel + Send + Sync> = Arc::new(ScriptedModel { script });
    let synth = DengjenSpeechSynthesizer::new(model).unwrap();
    Box::into_raw(Box::new(DengjenVoice::from(synth)))
}

fn params(mode: i32, nonblocking: u8, log: &'static EventLog) -> SynthesisParams {
    SynthesisParams {
        struct_size: SYNTHESIS_PARAMS_V1_SIZE,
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

fn speak(voice: *mut DengjenVoice, params: SynthesisParams) -> ExternError {
    let mut out_error = ExternError::default();
    // SAFETY: `voice` comes from `voice_with` and is live; the text is a valid C string.
    unsafe {
        libdengjenSpeak(voice, FfiStr::from_cstr(c"hello"), &params, &mut out_error);
    }
    out_error
}

#[test]
fn nonblocking_speak_reports_events_from_a_worker_thread() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let voice = voice_with(Script::Speak);
    let out_error = speak(voice, params(synth_mode::SYNTH_MODE_LAZY, 1, log));
    assert!(out_error.get_code().is_success());
    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) >= 1);
    assert_eq!(log.count(synth_event::SYNTH_EVENT_ERROR), 0);
    let entries = log.entries.lock().unwrap();
    assert!(entries
        .iter()
        .all(|(_, _, thread)| *thread != std::thread::current().id()));
    // SAFETY: `voice` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(voice) };
}

#[test]
fn nonblocking_worker_panic_becomes_an_inference_error_event() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let voice = voice_with(Script::PanicOnSpeak);
    let out_error = speak(voice, params(synth_mode::SYNTH_MODE_LAZY, 1, log));
    assert!(out_error.get_code().is_success());
    assert!(log.wait_for(synth_event::SYNTH_EVENT_ERROR, 1));
    let entries = log.entries.lock().unwrap();
    let codes: Vec<i32> = entries
        .iter()
        .filter(|e| e.0 == synth_event::SYNTH_EVENT_ERROR)
        .map(|e| e.1)
        .collect();
    assert_eq!(codes, vec![error_codes::INFERENCE_ERROR]);
    // SAFETY: `voice` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(voice) };
}

#[test]
fn invalid_synthesis_mode_returns_the_mode_error_without_events() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let voice = voice_with(Script::Speak);
    let out_error = speak(voice, params(99, 0, log));
    assert_eq!(
        out_error.get_code().code(),
        error_codes::INVALID_SYNTHESIS_MODE
    );
    assert!(log.entries.lock().unwrap().is_empty());
    // SAFETY: the message was allocated by `call_with_result`; `voice` is live and unused after.
    unsafe {
        out_error.manually_release();
        libdengjenUnloadDengjenVoice(voice);
    }
}

#[test]
fn cancelling_a_realtime_synthesis_stops_the_stream_and_still_finishes() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let voice = voice_with(Script::SlowStream);
    let out_error = speak(voice, params(synth_mode::SYNTH_MODE_REALTIME, 1, log));
    assert!(out_error.get_code().is_success());
    assert!(log.wait_for(synth_event::SYNTH_EVENT_SPEECH, 1));

    let mut cancel_error = ExternError::default();
    // SAFETY: `voice` is live; cancelling from the thread that started the synthesis is allowed.
    unsafe { libdengjenCancel(voice, &mut cancel_error) };
    assert!(cancel_error.get_code().is_success());

    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) < SLOW_STREAM_CHUNKS);
    // SAFETY: `voice` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(voice) };
}

#[test]
fn unloading_a_voice_stops_and_drains_a_running_lazy_synthesis() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let voice = voice_with(Script::SlowStream);
    let out_error = speak(voice, params(synth_mode::SYNTH_MODE_LAZY, 1, log));
    assert!(out_error.get_code().is_success());
    assert!(log.wait_for(synth_event::SYNTH_EVENT_SPEECH, 1));

    // SAFETY: `voice` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(voice) };

    let settled = log.entries.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(log.entries.lock().unwrap().len(), settled);
    assert_eq!(log.count(synth_event::SYNTH_EVENT_FINISHED), 1);
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) < SLOW_STREAM_CHUNKS);
}

static OTHER_VOICE: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_the_other_voice(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let other = OTHER_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !other.is_null() {
        // SAFETY: the test stores a live voice that nothing else uses afterwards.
        unsafe { libdengjenUnloadDengjenVoice(other) };
    }
    record_event(event, user_data)
}

#[test]
fn unloading_another_voice_from_a_callback_still_drains_it() {
    static OWNER_LOG: EventLog = EventLog::new();
    static OTHER_LOG: EventLog = EventLog::new();
    let other = voice_with(Script::SlowStream);
    let out_error = speak(other, params(synth_mode::SYNTH_MODE_LAZY, 1, &OTHER_LOG));
    assert!(out_error.get_code().is_success());
    assert!(OTHER_LOG.wait_for(synth_event::SYNTH_EVENT_SPEECH, 1));
    OTHER_VOICE.store(other, Ordering::SeqCst);

    let owner = voice_with(Script::Speak);
    let mut owner_params = params(synth_mode::SYNTH_MODE_LAZY, 1, &OWNER_LOG);
    owner_params.callback = Some(unload_the_other_voice);
    let out_error = speak(owner, owner_params);
    assert!(out_error.get_code().is_success());
    assert!(OWNER_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));

    let settled = OTHER_LOG.entries.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(OTHER_LOG.entries.lock().unwrap().len(), settled);
    assert_eq!(OTHER_LOG.count(synth_event::SYNTH_EVENT_FINISHED), 1);
    // SAFETY: `owner` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(owner) };
}

static SELF_VOICE: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_own_voice(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let own = SELF_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        // SAFETY: the test stores a live voice that nothing else uses afterwards.
        unsafe { libdengjenUnloadDengjenVoice(own) };
    }
    record_event(event, user_data)
}

// A callback that unloads its own voice may free its context, so the worker must not call it
// again with FINISHED. The sleep covers the window in which a stray FINISHED would arrive.
#[test]
fn a_callback_that_unloads_its_own_voice_gets_no_finished_afterwards() {
    static LOG: EventLog = EventLog::new();
    let voice = voice_with(Script::SlowStream);
    SELF_VOICE.store(voice, Ordering::SeqCst);
    let mut self_unloading = params(synth_mode::SYNTH_MODE_LAZY, 1, &LOG);
    self_unloading.callback = Some(unload_own_voice);

    let out_error = speak(voice, self_unloading);
    assert!(out_error.get_code().is_success());
    assert!(LOG.wait_for(synth_event::SYNTH_EVENT_SPEECH, 1));

    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(LOG.count(synth_event::SYNTH_EVENT_FINISHED), 0);
}

static BYSTANDER_LOG: EventLog = EventLog::new();
static BYSTANDER_VOICE: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static UNLOADING_VOICE: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_own_voice_then_speak_with_another(
    event: SynthesisEvent,
    user_data: *mut c_void,
) -> u8 {
    let own = UNLOADING_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        // SAFETY: the test stores a live voice that nothing else uses afterwards.
        unsafe { libdengjenUnloadDengjenVoice(own) };
        let bystander = BYSTANDER_VOICE.load(Ordering::SeqCst);
        let blocking = params(synth_mode::SYNTH_MODE_LAZY, 0, &BYSTANDER_LOG);
        assert!(speak(bystander, blocking).get_code().is_success());
    }
    record_event(event, user_data)
}

#[test]
fn a_self_unload_does_not_suppress_finished_for_another_live_voice() {
    static LOG: EventLog = EventLog::new();
    let bystander = voice_with(Script::Speak);
    BYSTANDER_VOICE.store(bystander, Ordering::SeqCst);
    let own = voice_with(Script::SlowStream);
    UNLOADING_VOICE.store(own, Ordering::SeqCst);
    let mut self_unloading = params(synth_mode::SYNTH_MODE_LAZY, 1, &LOG);
    self_unloading.callback = Some(unload_own_voice_then_speak_with_another);

    let out_error = speak(own, self_unloading);
    assert!(out_error.get_code().is_success());

    assert!(BYSTANDER_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    // SAFETY: `bystander` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(bystander) };
}

#[test]
fn load_voice_rejects_an_unknown_model_type_instead_of_falling_back_to_piper() {
    let dir = std::env::temp_dir().join("dengjen_capi_load_voice_unknown_model_type");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    std::fs::write(&path, r#"{"model_type": "bark"}"#).unwrap();
    let result = load_voice(&path);
    assert!(
        matches!(&result, Err(DengjenError::InvalidConfiguration(msg)) if msg.contains("bark")),
        "unknown model_type must be an explicit configuration error"
    );
    std::fs::remove_dir_all(&dir).ok();
}
