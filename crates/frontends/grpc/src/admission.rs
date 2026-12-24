//! Server-wide caps that refuse work instead of queueing it.

use crate::error::{GrpcError, GrpcResult};
use crate::limits::Limits;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// A fixed number of concurrent jobs of one kind.
struct Slots {
    semaphore: Arc<Semaphore>,
    limit: usize,
    jobs: &'static str,
}

impl Slots {
    fn new(limit: usize, jobs: &'static str) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(limit)),
            limit,
            jobs,
        }
    }

    /// The permit frees the slot when dropped; a full set of slots is refused at once.
    fn acquire(&self) -> GrpcResult<OwnedSemaphorePermit> {
        Arc::clone(&self.semaphore)
            .try_acquire_owned()
            .map_err(|_| {
                GrpcError::ResourceExhausted(format!(
                    "Too many concurrent {}; the limit is {}",
                    self.jobs, self.limit
                ))
            })
    }
}

pub(crate) struct Admission {
    limits: Limits,
    synthesis: Slots,
    recognition: Slots,
    installs: Slots,
}

impl Admission {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            synthesis: Slots::new(limits.max_concurrent_synthesis, "synthesis tasks"),
            recognition: Slots::new(limits.max_concurrent_recognition, "recognitions"),
            installs: Slots::new(limits.max_concurrent_installs, "voice installs"),
            limits,
        }
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Covers both voice loading and synthesis.
    pub(crate) fn synthesis_permit(&self) -> GrpcResult<OwnedSemaphorePermit> {
        self.synthesis.acquire()
    }

    pub(crate) fn recognition_permit(&self) -> GrpcResult<OwnedSemaphorePermit> {
        self.recognition.acquire()
    }

    pub(crate) fn install_permit(&self) -> GrpcResult<OwnedSemaphorePermit> {
        self.installs.acquire()
    }

    pub(crate) fn check_text(&self, text: &str) -> GrpcResult<()> {
        let max = self.limits.max_text_bytes;
        if text.len() > max {
            return Err(GrpcError::InvalidArgument(format!(
                "Request text is {} bytes; the limit is {max} bytes",
                text.len()
            )));
        }
        Ok(())
    }

    /// Refuses a new key once [`Limits::max_voices`] voices are loaded.
    pub(crate) fn check_voice_count(&self, loaded: usize) -> GrpcResult<()> {
        let max = self.limits.max_voices;
        if loaded >= max {
            return Err(GrpcError::ResourceExhausted(format!(
                "Too many loaded voices; the limit is {max}"
            )));
        }
        Ok(())
    }
}
