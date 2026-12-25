//! Unload racing a submitting callback, another unload, and thread exit.
mod support;
use std::cell::Cell;
use std::sync::atomic::AtomicPtr;
use support::*;

const SPEECH: i32 = synth_event::SYNTH_EVENT_SPEECH;

static SELF_VOICE: AtomicPtr<DengjenVoice> = AtomicPtr::new(std::ptr::null_mut());

extern "C" fn unload_own_voice(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let own = SELF_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        unload(own);
    }
    record_event(event, user_data)
}

#[test]
fn l4_a_failure_after_the_callback_unloaded_its_own_voice_sends_no_event() {
    let voice = voice_with(Script::PanicOnSecondSentence);
    SELF_VOICE.store(voice, Ordering::SeqCst);
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 1, log);
    p.callback = Some(unload_own_voice);
    assert_eq!(speak(voice, &p).0, 0);
    assert!(log.wait_for(SPEECH, 1));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(log.types(), vec![SPEECH]);
}

static CONTESTED_VOICE: AtomicPtr<DengjenVoice> = AtomicPtr::new(std::ptr::null_mut());

static OTHER_UNLOAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Unloads its voice only after another thread's unload has already removed it.
extern "C" fn unload_behind_another_unload(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let own = CONTESTED_VOICE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !own.is_null() {
        let other = SendPtr(own);
        *OTHER_UNLOAD.lock().unwrap() = Some(std::thread::spawn(move || {
            let other = other;
            unload(other.0);
        }));
        wait_until("the other unload", || cancel(own).0 != 0);
        unload(own);
    }
    record_event(event, user_data)
}

#[test]
fn a_callback_unload_behind_another_unload_sends_no_further_event() {
    let voice = voice_with(Script::Speak);
    CONTESTED_VOICE.store(voice, Ordering::SeqCst);
    let log = EventLog::leak();
    let mut p = params(synth_mode::SYNTH_MODE_LAZY, 0, log);
    p.callback = Some(unload_behind_another_unload);
    assert_eq!(speak(voice, &p).0, 0);
    OTHER_UNLOAD.lock().unwrap().take().unwrap().join().unwrap();
    assert_eq!(log.types(), vec![SPEECH]);
}

static EXIT_UNLOAD_STARTED: AtomicBool = AtomicBool::new(false);
static EXIT_UNLOAD_RETURNED: AtomicBool = AtomicBool::new(false);

/// Unloads its voice when the owning thread's locals are destroyed.
struct UnloadAtThreadExit(Cell<*mut DengjenVoice>);

impl Drop for UnloadAtThreadExit {
    fn drop(&mut self) {
        EXIT_UNLOAD_STARTED.store(true, Ordering::SeqCst);
        unload(self.0.get());
        EXIT_UNLOAD_RETURNED.store(true, Ordering::SeqCst);
    }
}

thread_local! {
    static AT_EXIT: UnloadAtThreadExit =
        const { UnloadAtThreadExit(Cell::new(std::ptr::null_mut())) };
}

#[test]
fn an_unload_during_thread_exit_still_waits_for_running_calls() {
    static ORDER: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let gate = Gate::leak(1, &ORDER);
    let gated = voice_with(Script::Gate(gate));
    let log = EventLog::leak();
    assert_eq!(
        speak(gated, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)).0,
        0
    );
    wait_until("the gated call", || !ORDER.lock().unwrap().is_empty());

    let other = voice_with(Script::Speak);
    let target = SendPtr(gated);
    let quiet_voice = SendPtr(other);
    let exiting = std::thread::spawn(move || {
        let (target, quiet_voice) = (target, quiet_voice);
        // Registered before the library's own thread locals, so it is destroyed after them.
        AT_EXIT.with(|at_exit| at_exit.0.set(target.0));
        let quiet = EventLog::leak();
        assert_eq!(
            speak(
                quiet_voice.0,
                &params(synth_mode::SYNTH_MODE_LAZY, 0, quiet)
            )
            .0,
            0
        );
    });
    wait_until("the exit unload", || {
        EXIT_UNLOAD_STARTED.load(Ordering::SeqCst)
    });
    std::thread::sleep(Duration::from_millis(300));
    let returned_early = EXIT_UNLOAD_RETURNED.load(Ordering::SeqCst);
    gate.released.store(true, Ordering::SeqCst);
    exiting.join().unwrap();
    assert!(
        !returned_early,
        "the unload did not wait for the running call"
    );
    unload(other);
}
