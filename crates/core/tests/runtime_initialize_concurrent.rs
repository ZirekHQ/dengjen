#![cfg(feature = "ort-providers")]
//! Pins RULE-167: building and installing happen under one lock, so racing
//! `initialize` calls produce exactly one winner. Own process.
use dengjen_core::{environment, initialize, RuntimeSetup, RuntimeSetupError};
use std::sync::{mpsc, Arc, Barrier};
use std::time::Duration;

const THREADS: usize = 8;

#[test]
fn rule167_racing_initialize_calls_have_exactly_one_winner() {
    let barrier = Arc::new(Barrier::new(THREADS));
    let (tx, rx) = mpsc::channel();
    for i in 0..THREADS {
        let barrier = Arc::clone(&barrier);
        let tx = tx.clone();
        std::thread::spawn(move || {
            barrier.wait();
            let outcome = initialize(RuntimeSetup::new(format!("racer-{i}")));
            let kind = match outcome {
                Ok(()) => "ok",
                Err(RuntimeSetupError::AlreadyInitialized) => "already",
                Err(_) => "other",
            };
            let _ = tx.send(kind);
        });
    }
    drop(tx);

    let mut kinds = Vec::new();
    for _ in 0..THREADS {
        kinds.push(
            rx.recv_timeout(Duration::from_secs(120))
                .expect("hung or panicked"),
        );
    }
    assert_eq!(kinds.iter().filter(|k| **k == "ok").count(), 1, "{kinds:?}");
    assert_eq!(
        kinds.iter().filter(|k| **k == "already").count(),
        THREADS - 1,
        "{kinds:?}"
    );
    let a = environment().unwrap() as *const _ as usize;
    assert_eq!(environment().unwrap() as *const _ as usize, a);
}
