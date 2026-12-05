//! Threads that run nonblocking requests and their callbacks.
//!
//! A request blocks on output produced by the synthesis pool, so it must not occupy a pool
//! thread. Each delivery thread runs one request at a time and never starts another while it
//! waits, so the thread-locals that name its voice stay true for the whole request. An unload
//! runs its voice's unstarted requests on a temporary thread instead.

use super::*;
use std::sync::mpsc::{channel, Receiver, Sender};

pub(super) type Job = Box<dyn FnOnce() + Send + 'static>;

pub(super) struct DeliveryThreads {
    queue: Sender<Job>,
}

impl DeliveryThreads {
    pub(super) fn start(count: usize) -> Result<Self, String> {
        let (queue, jobs) = channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        for index in 0..count {
            let jobs = Arc::clone(&jobs);
            std::thread::Builder::new()
                .name(format!("dengjen_delivery_{index}"))
                .spawn(move || run_jobs(&jobs))
                .map_err(|why| format!("Failed to start a delivery thread: {why}"))?;
        }
        Ok(Self { queue })
    }

    pub(super) fn run(&self, job: impl FnOnce() + Send + 'static) -> DengjenResult<()> {
        self.queue
            .send(Box::new(job))
            .map_err(|_| DengjenError::OperationError("No delivery thread is running".to_string()))
    }
}

fn run_jobs(jobs: &Mutex<Receiver<Job>>) {
    loop {
        // A separate statement, so the lock is released before the job runs.
        let next = jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .recv();
        let Ok(job) = next else { return };
        // The panic hook has already reported it, and the thread must outlive its job.
        let _ = std::panic::catch_unwind(AssertUnwindSafe(job));
    }
}

/// Returns the shared delivery threads, one per synthesis pool thread, starting them on first use.
pub(super) fn delivery_threads() -> DengjenResult<&'static DeliveryThreads> {
    static THREADS: OnceLock<Result<DeliveryThreads, String>> = OnceLock::new();
    let count = synthesis_thread_pool()?.current_num_threads();
    THREADS
        .get_or_init(|| DeliveryThreads::start(count))
        .as_ref()
        .map_err(|message| DengjenError::OperationError(message.clone()))
}
