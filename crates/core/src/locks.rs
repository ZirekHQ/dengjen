//! Poison-tolerant lock guards and panic payload rendering (RULE-218).

use std::any::Any;
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

const NON_STRING_PAYLOAD: &str = "non-string panic payload";

/// Returns the guard even when a previous holder panicked; callers must
/// tolerate whatever state that holder left behind.
pub fn lock_ignoring_poison<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Returns the read guard even when a previous writer panicked; callers must
/// tolerate whatever state that writer left behind.
pub fn read_ignoring_poison<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

/// Returns the write guard even when a previous writer panicked; callers must
/// tolerate whatever state that writer left behind.
pub fn write_ignoring_poison<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

/// Renders a caught panic payload as text, falling back to a fixed
/// description when the payload is neither `&str` nor `String`.
pub fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| NON_STRING_PAYLOAD.to_owned())
}
