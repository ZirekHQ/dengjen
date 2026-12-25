//! Unload racing a submitting callback.
mod support;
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
