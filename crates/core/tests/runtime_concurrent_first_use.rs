#![cfg(feature = "ort-providers")]
//! Pins RULE-167: concurrent first use yields one environment. Own process.
use dengjen_core::environment;
use std::sync::{mpsc, Arc, Barrier};
use std::time::Duration;

const THREADS: usize = 16;

#[test]
fn rule167_concurrent_first_use_returns_one_static_pointer() {
    let barrier = Arc::new(Barrier::new(THREADS));
    let (tx, rx) = mpsc::channel();
    for _ in 0..THREADS {
        let barrier = Arc::clone(&barrier);
        let tx = tx.clone();
        std::thread::spawn(move || {
            barrier.wait();
            let address = environment().map(|e| e as *const _ as usize);
            let _ = tx.send(address.map_err(|e| e.to_string()));
        });
    }
    drop(tx);

    let mut addresses = Vec::new();
    for _ in 0..THREADS {
        let received = rx
            .recv_timeout(Duration::from_secs(120))
            .expect("a thread hung or panicked");
        addresses.push(received.expect("environment() failed"));
    }
    assert_eq!(addresses.len(), THREADS);
    assert!(addresses.iter().all(|a| *a == addresses[0]));
    assert_eq!(environment().unwrap() as *const _ as usize, addresses[0]);
}
