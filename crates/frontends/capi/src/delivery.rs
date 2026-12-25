//! Threads that run nonblocking requests and their callbacks.
//!
//! A request blocks on output produced by the synthesis pool, so it must not occupy a pool
//! thread. Each delivery thread runs one request at a time, in arrival order, and never starts
//! another while it waits, so the thread-local frames that name its voice stay true for the
//! whole request.

use dengjen_core::lock_ignoring_poison;
use dengjen_tts::synthesis_thread_pool;
use dengjen_tts_core::{DengjenError, DengjenResult};
use std::panic::AssertUnwindSafe;
use std::sync::mpsc::{channel, Receiver, RecvError, Sender};
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) type Job = Box<dyn FnOnce() + Send + 'static>;

pub(crate) struct DeliveryThreads {
    queue: Sender<Job>,
}

impl DeliveryThreads {
    fn start(count: usize) -> Result<Self, String> {
        let (queue, jobs) = channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        (0..count).try_for_each(|index| {
            let jobs = Arc::clone(&jobs);
            std::thread::Builder::new()
                .name(format!("dengjen_delivery_{index}"))
                .spawn(move || run_jobs(&jobs))
                .map(drop)
                .map_err(|why| format!("Failed to start a delivery thread: {why}"))
        })?;
        Ok(Self { queue })
    }

    pub(crate) fn run(&self, job: impl FnOnce() + Send + 'static) -> DengjenResult<()> {
        self.queue
            .send(Box::new(job))
            .map_err(|_| DengjenError::OperationError("No delivery thread is running".to_string()))
    }
}

#[cfg(test)]
impl DeliveryThreads {
    /// Accepts jobs but runs none while the returned receiver lives; refuses them once it drops.
    pub(crate) fn without_threads() -> (Self, Receiver<Job>) {
        let (queue, jobs) = channel();
        (Self { queue }, jobs)
    }
}

fn run_jobs(jobs: &Mutex<Receiver<Job>>) {
    while let Ok(job) = next_job(jobs) {
        // The panic hook has already reported it, and the thread must outlive its job.
        let _ = std::panic::catch_unwind(AssertUnwindSafe(job));
    }
}

/// Waits for the next job; the queue lock is released before the caller runs it.
fn next_job(jobs: &Mutex<Receiver<Job>>) -> Result<Job, RecvError> {
    lock_ignoring_poison(jobs).recv()
}

/// The shared delivery threads, one per synthesis pool thread, started on first use. A failed
/// start is permanent.
pub(crate) fn delivery_threads() -> DengjenResult<&'static DeliveryThreads> {
    static THREADS: OnceLock<Result<DeliveryThreads, String>> = OnceLock::new();
    let count = synthesis_thread_pool()?.current_num_threads();
    THREADS
        .get_or_init(|| DeliveryThreads::start(count))
        .as_ref()
        .map_err(|message| DengjenError::OperationError(message.clone()))
}
