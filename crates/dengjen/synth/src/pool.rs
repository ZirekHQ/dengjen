//! The threads that synthesis runs on (RULE-174).

use std::num::NonZeroUsize;
use std::sync::OnceLock;
use std::thread::available_parallelism;

use dengjen_tts_core::{DengjenError, DengjenResult};
use rayon::{ThreadPool, ThreadPoolBuilder};

const THREADS_PER_CORE: usize = 4;
const FALLBACK_CORES: usize = 4;
const MAX_DEFAULT_BATCH_SIZE: NonZeroUsize = NonZeroUsize::new(4).unwrap();

static POOL: OnceLock<Result<ThreadPool, String>> = OnceLock::new();

/// Returns the shared synthesis thread pool, building it on first use.
///
/// A job on this pool must not consume a [`RealtimeSpeechStream`](crate::RealtimeSpeechStream):
/// the stream's producer runs here too, so enough blocked consumers deadlock the pool.
///
/// # Errors
///
/// Returns [`DengjenError::OperationError`] on every call when the pool could not be built.
pub fn synthesis_thread_pool() -> DengjenResult<&'static ThreadPool> {
    POOL.get_or_init(build)
        .as_ref()
        .map_err(|message| DengjenError::OperationError(message.clone()))
}

fn build() -> Result<ThreadPool, String> {
    let cores = available_parallelism().map_or(FALLBACK_CORES, NonZeroUsize::get);
    ThreadPoolBuilder::new()
        .num_threads(cores * THREADS_PER_CORE)
        .thread_name(|index| format!("dengjen_synth_{index}"))
        .build()
        .map_err(|why| format!("Failed to build the synthesis thread pool: {why}"))
}

/// Returns the batch size to use when the caller has no preference: the core count, at most `MAX_DEFAULT_BATCH_SIZE`.
///
/// Backends run one inference at a time, so a larger batch only lengthens the queue.
pub fn default_batch_size() -> NonZeroUsize {
    available_parallelism()
        .unwrap_or(NonZeroUsize::MIN)
        .min(MAX_DEFAULT_BATCH_SIZE)
}
