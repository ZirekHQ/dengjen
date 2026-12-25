//! Synthesis modes, and the events a speak request delivers to its callback.

use crate::errors::FfiError;
use ffi_support::ExternError;
use std::ffi::c_void;

pub mod synth_event {
    pub const SYNTH_EVENT_SPEECH: i32 = 0;
    pub const SYNTH_EVENT_FINISHED: i32 = 1;
    pub const SYNTH_EVENT_ERROR: i32 = 2;
}

pub mod synth_mode {
    pub const SYNTH_MODE_LAZY: i32 = 0;
    pub const SYNTH_MODE_PARALLEL: i32 = 1;
    pub const SYNTH_MODE_REALTIME: i32 = 2;
    pub const SYNTH_MODE_BATCHED: i32 = 3;
}

/// Receives each event of a speak request; a non-zero return stops the request.
pub type SpeechSynthesisCallback = extern "C" fn(SynthesisEvent, *mut c_void) -> u8;

/// One event of a speak request. The callee owns it and frees it with
/// `libdengjenFreeSynthesisEvent`. SPEECH events carry raw 16-bit PCM in `data`; ERROR events
/// carry the failure in `error_ptr`.
#[repr(C)]
pub struct SynthesisEvent {
    pub event_type: i32,
    pub error_ptr: *mut ExternError,
    pub len: i64,
    pub data: *mut u8,
}

impl SynthesisEvent {
    pub(crate) fn speech(pcm: Vec<u8>) -> Self {
        Self::new(synth_event::SYNTH_EVENT_SPEECH, std::ptr::null_mut(), pcm)
    }

    pub(crate) fn error(error: FfiError) -> Self {
        let error_ptr = Box::into_raw(Box::new(ExternError::from(error)));
        Self::new(synth_event::SYNTH_EVENT_ERROR, error_ptr, Vec::new())
    }

    pub(crate) fn finished() -> Self {
        Self::new(
            synth_event::SYNTH_EVENT_FINISHED,
            std::ptr::null_mut(),
            Vec::new(),
        )
    }

    fn new(event_type: i32, error_ptr: *mut ExternError, bytes: Vec<u8>) -> Self {
        let bytes = bytes.into_boxed_slice();
        let len = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        Self {
            event_type,
            error_ptr,
            len,
            data: Box::into_raw(bytes).cast::<u8>(),
        }
    }

    /// Frees the bytes and the error this event owns.
    ///
    /// # Safety
    /// `self` must have been built by this module and not released before.
    pub(crate) unsafe fn release(self) {
        let byte_count = usize::try_from(self.len).unwrap_or(0);
        let bytes = std::ptr::slice_from_raw_parts_mut(self.data, byte_count);
        // SAFETY: `new` leaked exactly this `Box<[u8]>`, and the caller releases it once.
        drop(unsafe { Box::from_raw(bytes) });
        if !self.error_ptr.is_null() {
            // SAFETY: only `error` sets a non-null `error_ptr`, from `Box::into_raw`.
            let error = unsafe { Box::from_raw(self.error_ptr) };
            // SAFETY: `ExternError` does not free its message on drop; this is its one release.
            unsafe { error.manually_release() };
        }
    }
}
