//! The diagnostic span around each item a speech stream yields.

use dengjen_tts_core::DengjenResult;

/// Runs `produce` inside the span of chunk `chunk_index` and reports the size of a successful chunk.
pub(crate) fn trace_chunk<T>(
    chunk_index: usize,
    sample_count: fn(&T) -> usize,
    produce: impl FnOnce() -> DengjenResult<T>,
) -> DengjenResult<T> {
    tracing::debug_span!("chunk", chunk_index).in_scope(|| {
        produce().inspect(|chunk| {
            tracing::debug!(sample_count = sample_count(chunk), "chunk_ready");
        })
    })
}
