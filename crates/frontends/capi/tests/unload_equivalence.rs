//! Unload behaviour: nonblocking syntheses are stopped and drained, cross-voice unloads from
//! callbacks, cycles and self-unload. `approved_changes.rs` covers unload during a speech call.
mod support;
use std::sync::atomic::{AtomicI32, AtomicPtr};
use support::*;

const SPEECH: i32 = synth_event::SYNTH_EVENT_SPEECH;
const FINISHED: i32 = synth_event::SYNTH_EVENT_FINISHED;

static EXCLUSIVE: Mutex<()> = Mutex::new(());

fn exclusive() -> std::sync::MutexGuard<'static, ()> {
    EXCLUSIVE.lock().unwrap_or_else(|p| p.into_inner())
}

fn slow() -> *mut DengjenVoice {
    voice_with(Script::Stream {
        chunks: 2000,
        sleep_ms: 5,
    })
}

fn assert_quiet_after(log: &EventLog) {
    let settled = log.entries.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        log.entries.lock().unwrap().len(),
        settled,
        "events arrived after unload returned"
    );
}

#[test]
fn rule157_unload_stops_and_drains_a_running_nonblocking_synthesis() {
    let _lock = exclusive();
    let voice = slow();
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)).0,
        0
    );
    assert!(log.wait_for(SPEECH, 1));
    unload(voice);
    assert_quiet_after(log);
    assert_eq!(log.count(FINISHED), 1);
    assert!(log.count(SPEECH) < 2000);
}

#[test]
fn rule157_unload_stops_a_realtime_nonblocking_synthesis_too() {
    let _lock = exclusive();
    let voice = slow();
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 1, log)).0,
        0
    );
    assert!(log.wait_for(SPEECH, 1));
    unload(voice);
    assert_quiet_after(log);
    assert_eq!(log.count(FINISHED), 1);
}

#[test]
fn rule157_repeated_load_speak_unload_cycles_leave_no_stray_events() {
    let _lock = exclusive();
    for round in 0..20 {
        let voice = voice_with(Script::Stream {
            chunks: 50,
            sleep_ms: 1,
        });
        let log = EventLog::leak();
        assert_eq!(
            speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)).0,
            0,
            "round {round}"
        );
        unload(voice);
        assert_quiet_after(log);
        assert!(log.count(FINISHED) <= 1, "round {round}");
    }
}

static OTHER_VOICE: AtomicPtr<DengjenVoice> = AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_the_other_voice(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let other = OTHER_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !other.is_null() {
        unload(other);
    }
    record_event(event, user_data)
}

#[test]
fn rule157_unloading_another_voice_from_a_callback_still_drains_it() {
    let _lock = exclusive();
    let other = slow();
    let other_log = EventLog::leak();
    assert_eq!(
        speak(other, &params(synth_mode::SYNTH_MODE_LAZY, 1, other_log)).0,
        0
    );
    assert!(other_log.wait_for(SPEECH, 1));
    OTHER_VOICE.store(other, Ordering::SeqCst);

    let owner = voice_with(Script::Speak);
    let owner_log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 1, owner_log);
    p.callback = Some(unload_the_other_voice);
    assert_eq!(speak(owner, &p).0, 0);
    assert!(owner_log.wait_for(FINISHED, 1));
    assert_quiet_after(other_log);
    assert_eq!(other_log.count(FINISHED), 1);
    unload(owner);
}

static CYCLE: [AtomicPtr<DengjenVoice>; 2] = [
    AtomicPtr::new(std::ptr::null_mut()),
    AtomicPtr::new(std::ptr::null_mut()),
];
static CYCLE_ENTERED: AtomicUsize = AtomicUsize::new(0);

extern "C" fn unload_in_a_cycle<const OTHER: usize>(
    event: SynthesisEvent,
    user_data: *mut c_void,
) -> u8 {
    let other = CYCLE[OTHER].swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !other.is_null() {
        CYCLE_ENTERED.fetch_add(1, Ordering::SeqCst);
        let deadline = Instant::now() + TIMEOUT;
        while CYCLE_ENTERED.load(Ordering::SeqCst) < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        unload(other);
    }
    record_event(event, user_data)
}

#[test]
fn rule157_voices_unloading_each_other_from_callbacks_both_return() {
    let _lock = exclusive();
    let voices = [slow(), slow()];
    CYCLE[0].store(voices[0], Ordering::SeqCst);
    CYCLE[1].store(voices[1], Ordering::SeqCst);
    let first_log = EventLog::leak();
    let second_log = EventLog::leak();
    let mut first = params(synth_mode::SYNTH_MODE_LAZY, 1, first_log);
    first.callback = Some(unload_in_a_cycle::<1>);
    let mut second = params(synth_mode::SYNTH_MODE_LAZY, 1, second_log);
    second.callback = Some(unload_in_a_cycle::<0>);
    assert_eq!(speak(voices[0], &first).0, 0);
    assert_eq!(speak(voices[1], &second).0, 0);
    assert!(
        first_log.wait_for(FINISHED, 1),
        "first unload never returned"
    );
    assert!(
        second_log.wait_for(FINISHED, 1),
        "second unload never returned"
    );
}

static SELF_VOICE: AtomicPtr<DengjenVoice> = AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_own_voice(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let own = SELF_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        unload(own);
    }
    record_event(event, user_data)
}

#[test]
fn rule157_182_a_callback_that_unloads_its_own_voice_gets_no_finished() {
    let _lock = exclusive();
    let voice = slow();
    SELF_VOICE.store(voice, Ordering::SeqCst);
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 1, log);
    p.callback = Some(unload_own_voice);
    assert_eq!(speak(voice, &p).0, 0);
    assert!(log.wait_for(SPEECH, 1));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(log.count(FINISHED), 0);
}

static BYSTANDER: AtomicPtr<DengjenVoice> = AtomicPtr::new(std::ptr::null_mut());
static UNLOADING: AtomicPtr<DengjenVoice> = AtomicPtr::new(std::ptr::null_mut());
static BYSTANDER_LOG: AtomicPtr<EventLog> = AtomicPtr::new(std::ptr::null_mut());
static BYSTANDER_CODE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn unload_self_then_speak_with_another(
    event: SynthesisEvent,
    user_data: *mut c_void,
) -> u8 {
    let own = UNLOADING.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        unload(own);
        // SAFETY: the test stores a leaked, never freed log.
        let log: &'static EventLog = unsafe { &*BYSTANDER_LOG.load(Ordering::SeqCst) };
        let blocking = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
        let code = speak(BYSTANDER.load(Ordering::SeqCst), &blocking).0;
        BYSTANDER_CODE.store(code, Ordering::SeqCst);
    }
    record_event(event, user_data)
}

#[test]
fn rule182_a_self_unload_does_not_suppress_finished_for_another_live_voice() {
    let _lock = exclusive();
    let bystander = voice_with(Script::Speak);
    let bystander_log = EventLog::leak();
    BYSTANDER.store(bystander, Ordering::SeqCst);
    BYSTANDER_LOG.store(
        std::ptr::from_ref(bystander_log).cast_mut(),
        Ordering::SeqCst,
    );
    let own = slow();
    UNLOADING.store(own, Ordering::SeqCst);
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 1, log);
    p.callback = Some(unload_self_then_speak_with_another);
    assert_eq!(speak(own, &p).0, 0);
    assert!(bystander_log.wait_for(FINISHED, 1));
    assert_eq!(bystander_log.types(), vec![SPEECH, FINISHED]);
    wait_until("the bystander speak to return", || {
        BYSTANDER_CODE.load(Ordering::SeqCst) != -1
    });
    assert_eq!(BYSTANDER_CODE.load(Ordering::SeqCst), 0);
    unload(bystander);
}
