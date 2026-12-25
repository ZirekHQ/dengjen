//! Shared delivery pool: arrival order, cancel before start, unload from a callback while the pool
//! is busy.
//! Every test takes `EXCLUSIVE`, because they all need a known number of free delivery threads.
mod support;
use dengjen_tts::synthesis_thread_pool;
use support::*;

static EXCLUSIVE: Mutex<()> = Mutex::new(());

fn exclusive() -> std::sync::MutexGuard<'static, ()> {
    EXCLUSIVE.lock().unwrap_or_else(|p| p.into_inner())
}

fn pool_size() -> usize {
    synthesis_thread_pool().unwrap().current_num_threads()
}

fn new_order() -> &'static Mutex<Vec<usize>> {
    leak_kept(Mutex::new(Vec::new()))
}

struct Occupied {
    gates: Vec<&'static Gate>,
    logs: Vec<&'static EventLog>,
    voices: Vec<*mut DengjenVoice>,
}

fn occupy(count: usize, order: &'static Mutex<Vec<usize>>, first_id: usize) -> Occupied {
    let mut occupied = Occupied {
        gates: vec![],
        logs: vec![],
        voices: vec![],
    };
    for id in first_id..first_id + count {
        let gate = Gate::leak(id, order);
        let voice = voice_with(Script::Gate(gate));
        let log = EventLog::leak();
        assert_eq!(
            speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)).0,
            0
        );
        occupied.gates.push(gate);
        occupied.logs.push(log);
        occupied.voices.push(voice);
    }
    wait_until("the occupying requests to start", || {
        order.lock().unwrap().len() >= count
    });
    occupied
}

impl Occupied {
    fn release_all(self) {
        for gate in &self.gates {
            gate.released.store(true, Ordering::SeqCst);
        }
        for log in &self.logs {
            assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
        }
        for voice in self.voices {
            unload(voice);
        }
    }
}

#[test]
fn rule243_nonblocking_requests_start_in_arrival_order_on_a_fixed_pool() {
    let _lock = exclusive();
    let pool = pool_size();
    let order = new_order();
    let extra = 3;
    let all = occupy(pool, order, 0);
    // Pool is full: these wait in the queue, in this order.
    let mut waiting = Vec::new();
    for id in pool..pool + extra {
        let gate = Gate::leak(id, order);
        let voice = voice_with(Script::Gate(gate));
        let log = EventLog::leak();
        assert_eq!(
            speak(voice, &params(synth_mode::SYNTH_MODE_LAZY, 1, log)).0,
            0
        );
        waiting.push((gate, log, voice));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        order.lock().unwrap().len(),
        pool,
        "no request may start while every thread is busy"
    );
    let mut first: Vec<usize> = order.lock().unwrap().clone();
    first.sort_unstable();
    assert_eq!(first, (0..pool).collect::<Vec<_>>());

    // Free one thread at a time: the next queued request starts, oldest first.
    for (step, gate) in all.gates.iter().take(extra).enumerate() {
        gate.released.store(true, Ordering::SeqCst);
        wait_until("the next queued request to start", || {
            order.lock().unwrap().len() > pool + step
        });
        assert_eq!(order.lock().unwrap()[pool + step], pool + step);
    }
    for (gate, log, voice) in waiting {
        gate.released.store(true, Ordering::SeqCst);
        assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
        unload(voice);
    }
    all.release_all();
}

#[test]
fn rule181_cancel_before_a_queued_nonblocking_realtime_request_starts_means_no_speech() {
    let _lock = exclusive();
    let order = new_order();
    let busy = occupy(pool_size(), order, 0);
    let voice = voice_with(Script::Stream {
        chunks: 2000,
        sleep_ms: 5,
    });
    let log = EventLog::leak();
    assert_eq!(
        speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 1, log)).0,
        0
    );
    assert_eq!(cancel(voice), (0, String::new()));
    busy.release_all();

    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1));
    assert_eq!(log.count(synth_event::SYNTH_EVENT_SPEECH), 0);
    assert_eq!(log.count(synth_event::SYNTH_EVENT_ERROR), 0);
    unload(voice);
}

#[test]
fn rule243_more_concurrent_realtime_requests_than_threads_all_finish() {
    let _lock = exclusive();
    let voice = voice_with(Script::Stream {
        chunks: 2,
        sleep_ms: 1,
    });
    let log = EventLog::leak();
    let requests = pool_size() + 2;
    for _ in 0..requests {
        assert_eq!(
            speak(voice, &params(synth_mode::SYNTH_MODE_REALTIME, 1, log)).0,
            0
        );
    }
    assert!(log.wait_for(synth_event::SYNTH_EVENT_FINISHED, requests));
    assert_eq!(log.count(synth_event::SYNTH_EVENT_ERROR), 0);
    assert!(log.count(synth_event::SYNTH_EVENT_SPEECH) >= requests);
    unload(voice);
}

static OTHER: std::sync::atomic::AtomicPtr<DengjenVoice> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static OTHER_READY: AtomicBool = AtomicBool::new(false);

extern "C" fn unload_other_when_ready(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
    let deadline = Instant::now() + TIMEOUT;
    while !OTHER_READY.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    let other = OTHER.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !other.is_null() {
        unload(other);
    }
    record_event(event, user_data)
}

#[test]
fn rule128_157_unload_from_a_callback_does_not_wait_for_a_free_delivery_thread() {
    let _lock = exclusive();
    let order = new_order();
    let busy = occupy(pool_size() - 1, order, 0);
    let owner = voice_with(Script::Speak);
    let other = voice_with(Script::Stream {
        chunks: 2000,
        sleep_ms: 5,
    });
    OTHER.store(other, Ordering::SeqCst);
    let owner_log = EventLog::leak();
    let other_log = EventLog::leak();

    let mut owner_params = params(synth_mode::SYNTH_MODE_LAZY, 1, owner_log);
    owner_params.callback = Some(unload_other_when_ready);
    assert_eq!(speak(owner, &owner_params).0, 0);
    for _ in 0..2 {
        assert_eq!(
            speak(other, &params(synth_mode::SYNTH_MODE_LAZY, 1, other_log)).0,
            0
        );
    }
    OTHER_READY.store(true, Ordering::SeqCst);

    assert!(
        owner_log.wait_for(synth_event::SYNTH_EVENT_FINISHED, 1),
        "the unload never returned"
    );
    assert_eq!(other_log.count(synth_event::SYNTH_EVENT_FINISHED), 2);
    assert_eq!(other_log.count(synth_event::SYNTH_EVENT_SPEECH), 0);
    assert_eq!(other_log.count(synth_event::SYNTH_EVENT_ERROR), 0);
    busy.release_all();
    unload(owner);
}
