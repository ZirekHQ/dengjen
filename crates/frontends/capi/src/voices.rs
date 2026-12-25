//! Voice handles: opaque tokens looked up in a registry, so a stale handle is reported instead
//! of dereferenced.

use crate::activity::{mark_own_call_unloaded, Activity, Running};
use crate::errors::FfiError;
use crate::synthesis::CancelSlot;
use dengjen_core::lock_ignoring_poison;
use dengjen_tts::DengjenSpeechSynthesizer;
use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

/// A loaded voice, as the C caller sees it: an opaque handle, never dereferenced.
pub struct DengjenVoice {
    _opaque: [u8; 0],
}

/// What a handle names.
pub(crate) struct Voice {
    pub(crate) synth: DengjenSpeechSynthesizer,
    pub(crate) cancel: CancelSlot,
    pub(crate) activity: Arc<Activity>,
}

struct Registry {
    last: usize,
    voices: BTreeMap<usize, Arc<Voice>>,
}

/// Tokens start at 1 and are never reused, so a handle stays stale after its unload.
static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    last: 0,
    voices: BTreeMap::new(),
});

/// Registers `synth` and returns its new handle.
pub(crate) fn register(synth: DengjenSpeechSynthesizer) -> Result<*mut DengjenVoice, FfiError> {
    let mut registry = lock_ignoring_poison(&REGISTRY);
    let token = registry
        .last
        .checked_add(1)
        .ok_or_else(|| FfiError::Operation("no voice handles are left".to_string()))?;
    registry.last = token;
    let voice = Voice {
        synth,
        cancel: CancelSlot::default(),
        activity: Activity::new(token),
    };
    registry.voices.insert(token, Arc::new(voice));
    Ok(std::ptr::without_provenance_mut(token))
}

/// The voice behind `handle`, counted as busy until the lease drops.
pub(crate) fn lease(handle: *mut DengjenVoice) -> Result<Lease, FfiError> {
    if handle.is_null() {
        return Err(FfiError::NullPointer("voice_ptr"));
    }
    let registry = lock_ignoring_poison(&REGISTRY);
    let voice = registry
        .voices
        .get(&handle.addr())
        .ok_or(FfiError::InvalidHandle)?;
    Ok(Lease {
        _running: voice.activity.enter(),
        voice: Arc::clone(voice),
    })
}

/// Removes `handle`, stops its calls and waits for them; see [`Activity::close_and_wait`].
/// A null, stale or unknown handle does nothing.
pub(crate) fn unload(handle: *mut DengjenVoice) {
    if handle.is_null() {
        return;
    }
    let removed = lock_ignoring_poison(&REGISTRY)
        .voices
        .remove(&handle.addr());
    match removed {
        Some(voice) => {
            voice.cancel.cancel();
            voice.activity.close_and_wait();
        }
        // Another thread's unload may have removed the voice whose callback is running here.
        None if mark_own_call_unloaded(handle.addr()) => {}
        None => tracing::warn!("ignoring an unload of a voice handle that is not loaded"),
    }
}

/// A voice kept alive and counted as running for the duration of one call.
pub(crate) struct Lease {
    voice: Arc<Voice>,
    _running: Running,
}

impl Deref for Lease {
    type Target = Voice;

    fn deref(&self) -> &Voice {
        &self.voice
    }
}
