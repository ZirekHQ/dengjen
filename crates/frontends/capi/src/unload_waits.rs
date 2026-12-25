//! The unloads that callbacks are blocked in, kept free of cycles.

use dengjen_core::lock_ignoring_poison;
use std::sync::Mutex;

/// Each entry pairs a voice whose callback is running with the voice its unload waits for.
static WAITS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

/// A registered wait, removed on drop.
pub(crate) struct UnloadWait(Vec<(usize, usize)>);

impl UnloadWait {
    /// Registers that callbacks of every voice in `waiters` are about to wait for `target`.
    /// Returns `None` when `target` already waits for one of them, directly or through other
    /// voices, so waiting would deadlock. An empty `waiters` never closes a cycle.
    pub(crate) fn begin(waiters: &[usize], target: usize) -> Option<Self> {
        let mut waits = lock_ignoring_poison(&WAITS);
        if waiters
            .iter()
            .any(|&waiter| waits_on(&waits, target, waiter))
        {
            return None;
        }
        let edges: Vec<_> = waiters.iter().map(|&waiter| (waiter, target)).collect();
        waits.extend_from_slice(&edges);
        Some(Self(edges))
    }
}

impl Drop for UnloadWait {
    fn drop(&mut self) {
        let mut waits = lock_ignoring_poison(&WAITS);
        for edge in &self.0 {
            if let Some(index) = waits.iter().position(|wait| wait == edge) {
                waits.swap_remove(index);
            }
        }
    }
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
        let first = UnloadWait::begin(&[101], 102);
        let second = UnloadWait::begin(&[102], 103);
        assert!(first.is_some() && second.is_some());
        assert!(UnloadWait::begin(&[103], 101).is_none());

        drop(second);
        assert!(UnloadWait::begin(&[103], 101).is_some());
    }

    #[test]
    fn a_thread_outside_any_callback_may_always_wait() {
        assert!(UnloadWait::begin(&[], 201).is_some());
    }

    #[test]
    fn any_enclosing_voice_closing_the_cycle_refuses_the_wait() {
        let _held = UnloadWait::begin(&[301], 302);
        assert!(UnloadWait::begin(&[303, 302], 301).is_none());
    }
}
