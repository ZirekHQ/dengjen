//! Pins RULE-218 (poison-tolerant locks and panic_message).
use dengjen_core::{
    lock_ignoring_poison, panic_message, read_ignoring_poison, write_ignoring_poison,
};
use std::sync::{Arc, Mutex, RwLock};

fn poisoned_rwlock() -> Arc<RwLock<i32>> {
    let lock = Arc::new(RwLock::new(7));
    let poisoner = Arc::clone(&lock);
    let _ = std::thread::spawn(move || {
        let _guard = poisoner.write().unwrap();
        panic!("poison the lock");
    })
    .join();
    assert!(lock.is_poisoned());
    lock
}

#[test]
fn rule218_locks_a_mutex_poisoned_by_a_panicking_holder() {
    let mutex = Arc::new(Mutex::new(7));
    let poisoner = Arc::clone(&mutex);
    let _ = std::thread::spawn(move || {
        let _guard = poisoner.lock().unwrap();
        panic!("poison the mutex");
    })
    .join();
    assert!(mutex.is_poisoned());
    assert_eq!(*lock_ignoring_poison(&mutex), 7);
}

#[test]
fn rule218_lock_on_a_healthy_mutex_returns_its_value_and_allows_mutation() {
    let mutex = Mutex::new(String::from("a"));
    lock_ignoring_poison(&mutex).push('b');
    assert_eq!(*lock_ignoring_poison(&mutex), "ab");
}

#[test]
fn rule218_reads_a_lock_poisoned_by_a_panicking_writer() {
    assert_eq!(*read_ignoring_poison(&poisoned_rwlock()), 7);
}

#[test]
fn rule218_writes_a_lock_poisoned_by_a_panicking_writer() {
    let lock = poisoned_rwlock();
    *write_ignoring_poison(&lock) = 9;
    assert_eq!(*read_ignoring_poison(&lock), 9);
}

#[test]
fn rule218_read_and_write_on_a_healthy_lock() {
    let lock = RwLock::new(1);
    *write_ignoring_poison(&lock) += 4;
    assert_eq!(*read_ignoring_poison(&lock), 5);
}

#[test]
fn rule218_panic_message_renders_str_string_and_falls_back_for_others() {
    let from_str = std::panic::catch_unwind(|| panic!("static text")).unwrap_err();
    let from_string = std::panic::catch_unwind(|| panic!("{}", "owned text")).unwrap_err();
    let from_other = std::panic::catch_unwind(|| std::panic::panic_any(42_u8)).unwrap_err();

    assert_eq!(panic_message(from_str.as_ref()), "static text");
    assert_eq!(panic_message(from_string.as_ref()), "owned text");
    assert_eq!(
        panic_message(from_other.as_ref()),
        "non-string panic payload"
    );
}

#[test]
fn rule218_panic_message_edge_payloads() {
    let empty = std::panic::catch_unwind(|| std::panic::panic_any("")).unwrap_err();
    assert_eq!(panic_message(empty.as_ref()), "");

    let formatted = std::panic::catch_unwind(|| panic!("code {}", 7)).unwrap_err();
    assert_eq!(panic_message(formatted.as_ref()), "code 7");

    let boxed_str: Box<dyn std::any::Any + Send> = Box::new("boxed");
    assert_eq!(panic_message(boxed_str.as_ref()), "boxed");

    let owned: Box<dyn std::any::Any + Send> = Box::new(String::from("owned"));
    assert_eq!(panic_message(owned.as_ref()), "owned");

    let unit: Box<dyn std::any::Any + Send> = Box::new(());
    assert_eq!(panic_message(unit.as_ref()), "non-string panic payload");
}
