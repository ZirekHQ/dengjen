//! Tracks every call running on a voice, so unloading it can stop them and wait for them.

use crate::delivery::{DeliveryThreads, Job};
use crate::unload_waits::UnloadWait;
use dengjen_core::lock_ignoring_poison;
use dengjen_tts_core::DengjenResult;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// The calls in progress on one voice, and its accepted requests that have not started.
pub(crate) struct Activity {
    token: usize,
    closing: AtomicBool,
    running: Mutex<usize>,
    idle: Condvar,
    /// Accepted nonblocking requests that no thread has started yet, each with its own id.
    queued: Mutex<VecDeque<(u64, Job)>>,
    next_job_id: AtomicU64,
}

impl Activity {
    pub(crate) fn new(token: usize) -> Arc<Self> {
        Arc::new(Self {
            token,
            closing: AtomicBool::new(false),
            running: Mutex::new(0),
            idle: Condvar::new(),
            queued: Mutex::new(VecDeque::new()),
            next_job_id: AtomicU64::new(0),
        })
    }

    /// Counts one call as running until the returned value drops.
    pub(crate) fn enter(self: &Arc<Self>) -> Running {
        *lock_ignoring_poison(&self.running) += 1;
        Running(Arc::clone(self))
    }

    pub(crate) fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    /// Marks this thread as running a call of this voice that can invoke the host's callback.
    pub(crate) fn frame(&self) -> Frame {
        Frame::enter(self.token)
    }

    /// Queues `job` and asks a delivery thread to run the oldest queued job. When the delivery
    /// threads refuse, the error is returned and `job` is dropped, unless a thread already
    /// took it.
    pub(crate) fn submit(
        self: &Arc<Self>,
        delivery: &DeliveryThreads,
        job: Job,
    ) -> DengjenResult<()> {
        let id = self.enqueue(job);
        let activity = Arc::clone(self);
        delivery
            .run(move || {
                activity.run_next_queued();
            })
            .inspect_err(|_| drop(self.withdraw(id)))?;
        // An unload that looked at the queue before this push cannot see the job, and every
        // delivery thread may be waiting in that unload.
        if self.is_closing() {
            self.run_queued_aside();
        }
        Ok(())
    }

    fn enqueue(&self, job: Job) -> u64 {
        let id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        lock_ignoring_poison(&self.queued).push_back((id, job));
        id
    }

    /// Removes the queued job `id`; `None` when a thread has already taken it.
    fn withdraw(&self, id: u64) -> Option<Job> {
        let mut queued = lock_ignoring_poison(&self.queued);
        let index = queued.iter().position(|(queued_id, _)| *queued_id == id)?;
        queued.remove(index).map(|(_, job)| job)
    }

    /// Runs the oldest queued job, returning whether there was one.
    fn run_next_queued(&self) -> bool {
        // A separate statement, so the lock is released before the job runs.
        let next = lock_ignoring_poison(&self.queued).pop_front();
        next.map(|(_, job)| job()).is_some()
    }

    /// Starts the queued jobs on a temporary thread, because every delivery thread may be
    /// waiting in an unload.
    fn run_queued_aside(self: &Arc<Self>) {
        if lock_ignoring_poison(&self.queued).is_empty() {
            return;
        }
        let activity = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("dengjen_unload".to_string())
            .spawn(move || while activity.run_next_queued() {});
        if let Err(error) = spawned {
            tracing::warn!("no thread for the requests queued behind an unload: {error}");
        }
    }

    /// Stops new chunks from reaching callbacks, then waits until no call runs on the voice.
    ///
    /// Returns without waiting when this thread is inside a call of the voice, which would wait
    /// for itself, or when waiting would close a cycle of unloads between callbacks.
    pub(crate) fn close_and_wait(self: &Arc<Self>) {
        self.closing.store(true, Ordering::Release);
        if frames::mark_innermost_unloaded(self.token) {
            return;
        }
        self.run_queued_aside();
        let Some(_wait) = UnloadWait::begin(&frames::voices(), self.token) else {
            tracing::warn!("voices are unloading each other from callbacks: not waiting for one");
            return;
        };
        let mut running = lock_ignoring_poison(&self.running);
        while *running > 0 {
            running = self.idle.wait(running).unwrap_or_else(|p| p.into_inner());
        }
    }
}

/// One running call; dropping it may wake an unload.
pub(crate) struct Running(Arc<Activity>);

impl Drop for Running {
    fn drop(&mut self) {
        let mut running = lock_ignoring_poison(&self.0.running);
        *running -= 1;
        if *running == 0 {
            self.0.idle.notify_all();
        }
    }
}

/// Marks this thread's innermost call of voice `token` as unloaded; false when the thread is
/// inside none.
pub(crate) fn mark_own_call_unloaded(token: usize) -> bool {
    frames::mark_innermost_unloaded(token)
}

/// This thread's place inside a call of one voice, removed on drop. Not `Send`: it names a
/// position in the current thread's stack of frames.
pub(crate) struct Frame {
    depth: usize,
    _thread_bound: PhantomData<*const ()>,
}

impl Frame {
    fn enter(token: usize) -> Self {
        let depth = frames::push(token);
        Self {
            depth,
            _thread_bound: PhantomData,
        }
    }

    /// Whether a callback inside this frame unloaded the frame's own voice.
    pub(crate) fn unloaded_from_own_callback(&self) -> bool {
        frames::is_unloaded(self.depth)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        frames::truncate(self.depth);
    }
}

mod frames {
    use super::RefCell;

    struct FrameState {
        token: usize,
        unloaded: bool,
    }

    thread_local! {
        static FRAMES: RefCell<Vec<FrameState>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn push(token: usize) -> usize {
        FRAMES.with_borrow_mut(|frames| {
            frames.push(FrameState {
                token,
                unloaded: false,
            });
            frames.len() - 1
        })
    }

    pub(super) fn truncate(depth: usize) {
        FRAMES.with_borrow_mut(|frames| frames.truncate(depth));
    }

    pub(super) fn is_unloaded(depth: usize) -> bool {
        FRAMES.with_borrow(|frames| frames.get(depth).is_some_and(|frame| frame.unloaded))
    }

    /// Marks the innermost frame of voice `token` as unloaded; false when there is none.
    pub(super) fn mark_innermost_unloaded(token: usize) -> bool {
        // A thread whose locals are already destroyed is inside no call.
        FRAMES
            .try_with(|frames| {
                frames
                    .borrow_mut()
                    .iter_mut()
                    .rev()
                    .find(|frame| frame.token == token)
                    .map(|frame| frame.unloaded = true)
                    .is_some()
            })
            .unwrap_or(false)
    }

    /// The voices whose calls enclose this thread's current position.
    pub(super) fn voices() -> Vec<usize> {
        FRAMES
            .try_with(|frames| frames.borrow().iter().map(|frame| frame.token).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::time::Duration;

    fn reporting(ran: &Sender<&'static str>, name: &'static str) -> Job {
        let ran = ran.clone();
        Box::new(move || ran.send(name).unwrap())
    }

    #[test]
    fn withdraw_removes_the_named_job_when_a_later_one_is_queued() {
        let activity = Activity::new(1);
        let (ran, report) = channel();
        let first = activity.enqueue(reporting(&ran, "first"));
        activity.enqueue(reporting(&ran, "second"));
        assert!(activity.withdraw(first).is_some());
        assert!(activity.withdraw(first).is_none());
        while activity.run_next_queued() {}
        assert_eq!(report.try_iter().collect::<Vec<_>>(), ["second"]);
    }

    #[test]
    fn a_refused_submit_drops_its_own_job_and_keeps_the_others() {
        let activity = Activity::new(1);
        let (ran, report) = channel();
        let (delivery, jobs) = DeliveryThreads::without_threads();
        drop(jobs);
        activity.enqueue(reporting(&ran, "earlier"));
        assert!(activity
            .submit(&delivery, reporting(&ran, "refused"))
            .is_err());
        while activity.run_next_queued() {}
        assert_eq!(report.try_iter().collect::<Vec<_>>(), ["earlier"]);
    }

    #[test]
    fn a_job_submitted_while_closing_runs_without_a_delivery_thread() {
        let activity = Activity::new(1);
        activity.closing.store(true, Ordering::Release);
        let (ran, report) = channel();
        let (delivery, _jobs) = DeliveryThreads::without_threads();
        assert!(activity.submit(&delivery, reporting(&ran, "late")).is_ok());
        assert_eq!(report.recv_timeout(Duration::from_secs(10)), Ok("late"));
    }
}
