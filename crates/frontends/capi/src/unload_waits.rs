//! The unloads that nonblocking callbacks are blocked in, kept free of cycles.

use std::sync::{Mutex, MutexGuard};

/// Each entry pairs a callback's voice with the voice its unload waits for.
static WAITS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

/// The waiter id for a thread outside every voice callback. Such a wait never closes a cycle.
const NO_VOICE: usize = 0;

/// A registered wait, removed on drop.
pub(super) struct UnloadWait(Option<(usize, usize)>);

impl UnloadWait {
    /// Registers that `waiter` is about to wait for `target`. Returns `None` when `target`
    /// already waits for `waiter`, directly or through other voices, so waiting would deadlock.
    pub(super) fn begin(waiter: usize, target: usize) -> Option<Self> {
        if waiter == NO_VOICE {
            return Some(Self(None));
        }
        let mut waits = lock_waits();
        if waits_on(&waits, target, waiter) {
            return None;
        }
        waits.push((waiter, target));
        Some(Self(Some((waiter, target))))
    }
}

impl Drop for UnloadWait {
    fn drop(&mut self) {
        let Some(edge) = self.0 else { return };
        let mut waits = lock_waits();
        if let Some(index) = waits.iter().position(|&wait| wait == edge) {
            waits.swap_remove(index);
        }
    }
}

fn lock_waits() -> MutexGuard<'static, Vec<(usize, usize)>> {
    WAITS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn waits_on(waits: &[(usize, usize)], from: usize, to: usize) -> bool {
    from == to
        || waits
            .iter()
            .any(|&(waiter, target)| waiter == from && waits_on(waits, target, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_that_would_close_a_longer_cycle_is_refused_until_the_chain_breaks() {
        let first = UnloadWait::begin(101, 102);
        let second = UnloadWait::begin(102, 103);
        assert!(first.is_some() && second.is_some());
        assert!(UnloadWait::begin(103, 101).is_none());

        drop(second);
        assert!(UnloadWait::begin(103, 101).is_some());
    }

    #[test]
    fn a_thread_outside_any_callback_may_always_wait() {
        assert!(UnloadWait::begin(NO_VOICE, NO_VOICE).is_some());
    }
}
