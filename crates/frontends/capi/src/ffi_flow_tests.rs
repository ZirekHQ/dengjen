use super::*;
use dengjen_tts_core::{Audio, AudioInfo, AudioStreamIterator, Phonemes, SynthesisConfig};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum Script {
    Speak,
    PanicOnSpeak,
    SlowStream,
    /// Holds the first requests in phonemization until one per synthesis thread has arrived,
    /// or a timeout passes.
    CrowdedStream,
    /// Holds synthesis until `RELEASE_STUCK_SYNTHESIS` is set or a timeout passes.
    StuckSpeak,
}

static STUCK_SYNTHESIS_STARTED: AtomicBool = AtomicBool::new(false);
static RELEASE_STUCK_SYNTHESIS: AtomicBool = AtomicBool::new(false);

fn stay_stuck_until_released() {
    STUCK_SYNTHESIS_STARTED.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !RELEASE_STUCK_SYNTHESIS.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Waits until `expected` calls have been made in total, giving up after a timeout.
fn wait_for_a_crowd(expected: usize) {
    static ARRIVED: AtomicUsize = AtomicUsize::new(0);
    ARRIVED.fetch_add(1, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(5);
    while ARRIVED.load(Ordering::SeqCst) < expected && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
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
        if matches!(self.script, Script::CrowdedStream) {
            wait_for_a_crowd(synthesis_thread_pool()?.current_num_threads());
        }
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
        if matches!(self.script, Script::StuckSpeak) {
            stay_stuck_until_released();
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
        matches!(self.script, Script::SlowStream | Script::CrowdedStream)
    }
    fn stream_synthesis(
        &self,
        _phonemes: String,
        _chunk_size: usize,
        _chunk_padding: usize,
        _cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        let chunks = match self.script {
            Script::CrowdedStream => 1,
            _ => SLOW_STREAM_CHUNKS,
        };
        Ok(Box::new((0..chunks).map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            Ok(AudioSamples::from(vec![0.1; 160]))
        })))
    }
}

struct EventLog {
    entries: Mutex<Vec<(i32, i32, ThreadId)>>,
    audible_events: AtomicUsize,
}

impl EventLog {
    const fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            audible_events: AtomicUsize::new(0),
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
    if event.event_type == synth_event::SYNTH_EVENT_SPEECH && event.len > 0 {
        log.audible_events.fetch_add(1, Ordering::SeqCst);
    }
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

/// Holds delivery threads until dropped; only one test at a time may do so.
struct OccupiedDeliveryThreads {
    _release: Vec<std::sync::mpsc::Sender<()>>,
    _exclusive: std::sync::MutexGuard<'static, ()>,
}

/// Serialises the tests that need a known number of free delivery threads.
fn exclusive_use_of_delivery_threads() -> std::sync::MutexGuard<'static, ()> {
    static EXCLUSIVE: Mutex<()> = Mutex::new(());
    EXCLUSIVE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Blocks all delivery threads except `spare` of them.
fn occupy_delivery_threads(spare: usize) -> OccupiedDeliveryThreads {
    let exclusive = exclusive_use_of_delivery_threads();
    let threads = delivery::delivery_threads().unwrap();
    let count = synthesis_thread_pool().unwrap().current_num_threads();
    let (arrived, arrivals) = std::sync::mpsc::channel();
    let release = (spare..count)
        .map(|_| {
            let (release, released) = std::sync::mpsc::channel::<()>();
            let arrived = arrived.clone();
            let occupy = move || {
                arrived.send(()).unwrap();
                let _ = released.recv();
            };
            threads.run(occupy).unwrap();
            release
        })
        .collect::<Vec<_>>();
    for _ in &release {
        arrivals.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    OccupiedDeliveryThreads {
        _release: release,
        _exclusive: exclusive,
    }
}

#[test]
fn a_panicking_job_does_not_cost_a_delivery_thread() {
    let one_thread = delivery::DeliveryThreads::start(1).unwrap();
    let (ran, runs) = std::sync::mpsc::channel();
    one_thread.run(|| panic!("scripted job panic")).unwrap();
    one_thread.run(move || ran.send(()).unwrap()).unwrap();

    assert_eq!(runs.recv_timeout(Duration::from_secs(10)), Ok(()));
}

#[test]
fn a_waiting_nonblocking_request_never_runs_another_one_on_its_thread() {
    static STUCK_LOG: EventLog = EventLog::new();
    static QUEUED_LOG: EventLog = EventLog::new();
    let stuck = voice_with(Script::StuckSpeak);
    let queued = voice_with(Script::Speak);
    let one_free_thread = occupy_delivery_threads(1);
    let accepted = speak(
        stuck,
        params(synth_mode::SYNTH_MODE_PARALLEL, 1, &STUCK_LOG),
    );
    assert!(accepted.get_code().is_success());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !STUCK_SYNTHESIS_STARTED.load(Ordering::SeqCst) {
        assert!(
            std::time::Instant::now() < deadline,
            "the first request never started"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let accepted = speak(queued, params(synth_mode::SYNTH_MODE_LAZY, 1, &QUEUED_LOG));
    assert!(accepted.get_code().is_success());

    std::thread::sleep(Duration::from_millis(300));
    let ran_while_the_thread_was_waiting = QUEUED_LOG.count(synth_event::SYNTH_EVENT_FINISHED);
    RELEASE_STUCK_SYNTHESIS.store(true, Ordering::SeqCst);

    assert_eq!(ran_while_the_thread_was_waiting, 0);
    assert!(STUCK_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert!(QUEUED_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    drop(one_free_thread);
    for voice in [stuck, queued] {
        // SAFETY: `voice` is live and not used again.
        unsafe { libdengjenUnloadDengjenVoice(voice) };
    }
}

#[test]
fn cancelling_before_a_nonblocking_realtime_worker_starts_delivers_no_speech() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let voice = voice_with(Script::SlowStream);
    let busy_pool = occupy_delivery_threads(0);
    let out_error = speak(voice, params(synth_mode::SYNTH_MODE_REALTIME, 1, log));
    assert!(out_error.get_code().is_success());

    let mut cancel_error = ExternError::default();
    // SAFETY: `voice` is live and is not unloaded during this call.
    unsafe { libdengjenCancel(voice, &mut cancel_error) };
    assert!(cancel_error.get_code().is_success());
    drop(busy_pool);

    let finished = log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1);
    assert_eq!(log.count(synth_event::SYNTH_EVENT_SPEECH), 0);
    assert!(finished);
    assert_eq!(log.count(synth_event::SYNTH_EVENT_ERROR), 0);
    // SAFETY: `voice` is live and not used again.
    unsafe { libdengjenUnloadDengjenVoice(voice) };
}

#[test]
fn more_concurrent_nonblocking_realtime_requests_than_threads_all_finish() {
    static LOG: EventLog = EventLog::new();
    let log = &LOG;
    let _all_threads_free = exclusive_use_of_delivery_threads();
    let voice = voice_with(Script::CrowdedStream);
    let requests = synthesis_thread_pool().unwrap().current_num_threads() + 1;
    for _ in 0..requests {
        let out_error = speak(voice, params(synth_mode::SYNTH_MODE_REALTIME, 1, log));
        assert!(out_error.get_code().is_success());
    }

    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, requests));
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) >= requests);
    assert!(log.audible_events.load(Ordering::SeqCst) >= requests);
    assert_eq!(log.count(synth_event::SYNTH_EVENT_ERROR), 0);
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
    let _all_threads_free = exclusive_use_of_delivery_threads();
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

static CYCLE_VOICES: [std::sync::atomic::AtomicPtr<DengjenVoice>; 2] = [
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
];
static CYCLE_CALLBACKS_ENTERED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Waits until both callbacks run, then unloads the voice in slot `OTHER`.
extern "C" fn unload_in_a_cycle<const OTHER: usize>(
    event: SynthesisEvent,
    user_data: *mut c_void,
) -> u8 {
    let other = CYCLE_VOICES[OTHER].swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !other.is_null() {
        CYCLE_CALLBACKS_ENTERED.fetch_add(1, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(10);
        while CYCLE_CALLBACKS_ENTERED.load(Ordering::SeqCst) < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        // SAFETY: both voices are live, and the test does not use them again.
        unsafe { libdengjenUnloadDengjenVoice(other) };
    }
    record_event(event, user_data)
}

#[test]
fn voices_unloading_each_other_from_callbacks_both_return() {
    static FIRST_LOG: EventLog = EventLog::new();
    static SECOND_LOG: EventLog = EventLog::new();
    let _all_threads_free = exclusive_use_of_delivery_threads();
    let voices = [
        voice_with(Script::SlowStream),
        voice_with(Script::SlowStream),
    ];
    CYCLE_VOICES[0].store(voices[0], Ordering::SeqCst);
    CYCLE_VOICES[1].store(voices[1], Ordering::SeqCst);

    let mut first = params(synth_mode::SYNTH_MODE_LAZY, 1, &FIRST_LOG);
    first.callback = Some(unload_in_a_cycle::<1>);
    let mut second = params(synth_mode::SYNTH_MODE_LAZY, 1, &SECOND_LOG);
    second.callback = Some(unload_in_a_cycle::<0>);
    assert!(speak(voices[0], first).get_code().is_success());
    assert!(speak(voices[1], second).get_code().is_success());

    assert!(FIRST_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert!(SECOND_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
}

static QUEUED_VOICE: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static QUEUED_VOICE_REQUESTS_ACCEPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn unload_a_voice_with_queued_requests(
    event: SynthesisEvent,
    user_data: *mut c_void,
) -> u8 {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !QUEUED_VOICE_REQUESTS_ACCEPTED.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    if QUEUED_VOICE_REQUESTS_ACCEPTED.load(Ordering::SeqCst) {
        let other = QUEUED_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
        if !other.is_null() {
            // SAFETY: the flag says the test has finished using this live voice.
            unsafe { libdengjenUnloadDengjenVoice(other) };
        }
    }
    record_event(event, user_data)
}

#[test]
fn unloading_from_a_callback_does_not_wait_for_a_free_delivery_thread() {
    static OWNER_LOG: EventLog = EventLog::new();
    static OTHER_LOG: EventLog = EventLog::new();
    let one_free_thread = occupy_delivery_threads(1);
    let owner = voice_with(Script::Speak);
    let other = voice_with(Script::SlowStream);
    QUEUED_VOICE.store(other, Ordering::SeqCst);

    let mut owner_params = params(synth_mode::SYNTH_MODE_LAZY, 1, &OWNER_LOG);
    owner_params.callback = Some(unload_a_voice_with_queued_requests);
    assert!(speak(owner, owner_params).get_code().is_success());
    for _ in 0..2 {
        let queued = params(synth_mode::SYNTH_MODE_LAZY, 1, &OTHER_LOG);
        assert!(speak(other, queued).get_code().is_success());
    }
    QUEUED_VOICE_REQUESTS_ACCEPTED.store(true, Ordering::SeqCst);

    assert!(
        OWNER_LOG.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1),
        "the unload never returned"
    );
    assert_eq!(OTHER_LOG.count(synth_event::SYNTH_EVENT_FINISHED), 2);
    assert_eq!(OTHER_LOG.count(synth_event::SYNTH_EVENT_SPEECH), 0);
    assert_eq!(OTHER_LOG.count(synth_event::SYNTH_EVENT_ERROR), 0);
    drop(one_free_thread);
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
