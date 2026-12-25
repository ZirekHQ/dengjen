//! Speak requests: how they start, stream to the host's callback and end.

use crate::activity::{Activity, Frame};
use crate::delivery::delivery_threads;
use crate::errors::FfiError;
use crate::events::{synth_mode, SpeechSynthesisCallback, SynthesisEvent};
use crate::params::SynthesisParams;
use crate::runtime;
use crate::voices::{self, DengjenVoice, Lease, Voice};
use dengjen_core::{lock_ignoring_poison, panic_message, CancellationToken};
use dengjen_tts::{default_batch_size, AudioOutputConfig, DengjenSpeechSynthesizer, StreamMode};
use dengjen_tts_core::{AudioSamples, DengjenError, DengjenResult};
use dengjen_voice_loader::load_voice as load_model;
use std::ffi::c_void;
use std::ops::ControlFlow;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Phonemes per realtime chunk, and the phonemes of context each chunk overlaps by.
const REALTIME_CHUNK_SIZE: usize = 72;
const REALTIME_CHUNK_PADDING: usize = 3;

/// Loads the voice whose config is at `config_path` and returns its handle.
pub(crate) fn load_voice(config_path: &str) -> Result<*mut DengjenVoice, FfiError> {
    runtime::initialize()?;
    let model = load_model(Path::new(config_path))?;
    let synth = DengjenSpeechSynthesizer::new(model)?;
    voices::register(synth)
}

/// The cancellation token of the voice's most recent realtime request.
#[derive(Default)]
pub(crate) struct CancelSlot(Arc<Mutex<Option<CancellationToken>>>);

impl CancelSlot {
    /// Cancels the most recent realtime request, if it has not ended.
    pub(crate) fn cancel(&self) {
        if let Some(token) = lock_ignoring_poison(&self.0).as_ref() {
            token.cancel();
        }
    }

    /// Creates a request's token and, for realtime mode, makes it the one [`Self::cancel`] reaches.
    fn claim(&self, mode: i32) -> CancelClaim {
        let token = CancellationToken::new();
        if mode == synth_mode::SYNTH_MODE_REALTIME {
            *lock_ignoring_poison(&self.0) = Some(token.clone());
        }
        CancelClaim {
            slot: Arc::clone(&self.0),
            token,
        }
    }
}

/// A request's token; on drop it leaves the slot unless a later request took it over.
struct CancelClaim {
    slot: Arc<Mutex<Option<CancellationToken>>>,
    token: CancellationToken,
}

impl Drop for CancelClaim {
    fn drop(&mut self) {
        let mut held = lock_ignoring_poison(&self.slot);
        if held
            .as_ref()
            .is_some_and(|current| current.points_to_same_flag(&self.token))
        {
            *held = None;
        }
    }
}

/// The host's `user_data`, carried to a delivery thread.
#[derive(Clone, Copy)]
struct UserData(*mut c_void);

// SAFETY: the library never dereferences `user_data`; making it usable from the delivery threads
// is the caller's contract on `SynthesisParams`.
unsafe impl Send for UserData {}

/// Where a request's events go.
#[derive(Clone, Copy)]
struct Sink {
    callback: SpeechSynthesisCallback,
    user_data: UserData,
}

impl Sink {
    /// Delivers `event`; true when the host wants more.
    fn send(self, event: SynthesisEvent) -> bool {
        (self.callback)(event, self.user_data.0) == 0
    }
}

struct Request {
    text: String,
    sink: Sink,
    output: AudioOutputConfig,
    mode: i32,
    cancel: CancelClaim,
}

/// Starts a speak request. A blocking request returns when its last event is delivered; a
/// nonblocking one is queued and reports every later failure as an ERROR event.
pub(crate) fn speak(voice: Lease, text: String, params: &SynthesisParams) -> Result<(), FfiError> {
    let callback = params
        .callback
        .ok_or(FfiError::NullPointer("params.callback"))?;
    // Started before the request claims the cancel slot, so a failure leaves the slot alone.
    let delivery = (params.nonblocking != 0)
        .then(delivery_threads)
        .transpose()?;
    let request = Request {
        text,
        sink: Sink {
            callback,
            user_data: UserData(params.user_data),
        },
        output: params.output_config(),
        mode: params.mode,
        cancel: voice.cancel.claim(params.mode),
    };
    let Some(delivery) = delivery else {
        let frame = voice.activity.frame();
        return request.run(&voice, &frame);
    };
    let activity = Arc::clone(&voice.activity);
    activity.submit(delivery, Box::new(move || run_queued(&voice, request)))?;
    Ok(())
}

/// Runs a nonblocking request. A failure, including a panic, is sent as an ERROR event. When
/// the host's callback unloaded the voice itself, the failure is logged instead and no event
/// is sent, because the host may have freed `user_data`.
fn run_queued(voice: &Lease, request: Request) {
    let sink = request.sink;
    let frame = voice.activity.frame();
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| request.run(voice, &frame)))
        .unwrap_or_else(|payload| {
            let message = panic_message(payload.as_ref());
            Err(
                DengjenError::InferenceError(format!("synthesis worker panicked: {message}"))
                    .into(),
            )
        });
    match outcome {
        Err(error) if frame.unloaded_from_own_callback() => {
            tracing::warn!("a request failed after its callback unloaded the voice: {error}");
        }
        Err(error) => {
            sink.send(SynthesisEvent::error(error));
        }
        Ok(()) => {}
    }
}

impl Request {
    fn run(self, voice: &Voice, frame: &Frame) -> Result<(), FfiError> {
        let mode = stream_mode(self.mode, &self.cancel.token)?;
        let stream = (!voice.activity.is_closing())
            .then(|| {
                voice
                    .synth
                    .synthesize_samples(self.text, Some(self.output), mode)
            })
            .transpose()?;
        deliver(
            stream.into_iter().flatten(),
            self.sink,
            &voice.activity,
            frame,
        );
        Ok(())
    }
}

fn stream_mode(mode: i32, token: &CancellationToken) -> Result<StreamMode, FfiError> {
    match mode {
        synth_mode::SYNTH_MODE_LAZY => Ok(StreamMode::Lazy),
        synth_mode::SYNTH_MODE_PARALLEL => Ok(StreamMode::Parallel),
        synth_mode::SYNTH_MODE_BATCHED => Ok(StreamMode::Batched {
            batch_size: default_batch_size(),
        }),
        synth_mode::SYNTH_MODE_REALTIME => Ok(StreamMode::Realtime {
            chunk_size: REALTIME_CHUNK_SIZE,
            chunk_padding: REALTIME_CHUNK_PADDING,
            cancel_token: token.clone(),
        }),
        _ => Err(FfiError::InvalidSynthesisMode),
    }
}

/// Sends each chunk as a SPEECH event until the stream ends or fails, the host asks to stop, or
/// the voice is unloaded; a failure sends one ERROR. FINISHED follows the stream's end or an
/// unload, unless the host's callback unloaded the voice and may have freed `user_data`.
fn deliver(
    mut stream: impl Iterator<Item = DengjenResult<AudioSamples>>,
    sink: Sink,
    activity: &Activity,
    frame: &Frame,
) {
    let stopped = || activity.is_closing() || frame.unloaded_from_own_callback();
    let flow =
        std::iter::from_fn(|| (!stopped()).then(|| stream.next()).flatten()).try_for_each(|item| {
            match item {
                Ok(audio) if sink.send(SynthesisEvent::speech(audio.as_wave_bytes())) => {
                    ControlFlow::Continue(())
                }
                Ok(_) => ControlFlow::Break(()),
                Err(error) => {
                    sink.send(SynthesisEvent::error(error.into()));
                    ControlFlow::Break(())
                }
            }
        });
    if flow.is_continue() && !frame.unloaded_from_own_callback() {
        sink.send(SynthesisEvent::finished());
    }
}

/// Synthesizes `text` into the WAV file at `out_path`; no callback is involved.
pub(crate) fn speak_to_file(
    voice: &Voice,
    text: String,
    params: &SynthesisParams,
    out_path: &str,
) -> Result<(), FfiError> {
    voice
        .synth
        .synthesize_to_file(Path::new(out_path), text, Some(params.output_config()))
        .map_err(FfiError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule125_realtime_mode_uses_chunk_72_and_padding_3() {
        let mode = stream_mode(synth_mode::SYNTH_MODE_REALTIME, &CancellationToken::new());
        assert!(matches!(
            mode,
            Ok(StreamMode::Realtime {
                chunk_size: 72,
                chunk_padding: 3,
                ..
            })
        ));
    }

    #[test]
    fn rule042_batched_mode_uses_the_default_batch_size() {
        let mode = stream_mode(synth_mode::SYNTH_MODE_BATCHED, &CancellationToken::new());
        assert!(
            matches!(mode, Ok(StreamMode::Batched { batch_size }) if batch_size == default_batch_size())
        );
    }

    extern "C" fn record_type(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
        // SAFETY: the test passes a live `Mutex<Vec<i32>>` as `user_data`.
        let types = unsafe { &*user_data.cast::<Mutex<Vec<i32>>>() };
        lock_ignoring_poison(types).push(event.event_type);
        // SAFETY: `deliver` passed `event` to this callback, which frees it once.
        unsafe { event.release() };
        0
    }

    #[test]
    fn rule154_an_unloading_voice_synthesizes_no_chunk_and_still_finishes() {
        let activity = Activity::new(usize::MAX);
        activity.close_and_wait();
        let frame = activity.frame();
        let types = Mutex::new(Vec::<i32>::new());
        let pulled = std::cell::Cell::new(0);
        let stream = std::iter::from_fn(|| {
            pulled.set(pulled.get() + 1);
            None::<DengjenResult<AudioSamples>>
        });
        let sink = Sink {
            callback: record_type,
            user_data: UserData(std::ptr::from_ref(&types).cast_mut().cast()),
        };
        deliver(stream, sink, &activity, &frame);
        assert_eq!(pulled.get(), 0, "a chunk was synthesized during the unload");
        assert_eq!(
            *lock_ignoring_poison(&types),
            vec![crate::events::synth_event::SYNTH_EVENT_FINISHED]
        );
    }

    extern "C" fn record_and_mark_unloaded(event: SynthesisEvent, user_data: *mut c_void) -> u8 {
        crate::activity::mark_own_call_unloaded(usize::MAX - 1);
        record_type(event, user_data)
    }

    #[test]
    fn a_call_marked_unloaded_by_its_callback_synthesizes_no_further_chunk() {
        let activity = Activity::new(usize::MAX - 1);
        let frame = activity.frame();
        let types = Mutex::new(Vec::<i32>::new());
        let stream = (0..2).map(|_| Ok(AudioSamples::from(vec![0.1; 4])));
        let sink = Sink {
            callback: record_and_mark_unloaded,
            user_data: UserData(std::ptr::from_ref(&types).cast_mut().cast()),
        };
        deliver(stream, sink, &activity, &frame);
        assert_eq!(
            *lock_ignoring_poison(&types),
            vec![crate::events::synth_event::SYNTH_EVENT_SPEECH]
        );
    }

    #[test]
    fn a_finished_realtime_request_leaves_the_cancel_slot_empty() {
        let slot = CancelSlot::default();
        let claim = slot.claim(synth_mode::SYNTH_MODE_REALTIME);
        assert!(lock_ignoring_poison(&slot.0).is_some());
        drop(claim);
        assert!(lock_ignoring_poison(&slot.0).is_none());
    }

    #[test]
    fn an_earlier_request_ending_leaves_the_later_request_cancellable() {
        let slot = CancelSlot::default();
        let first = slot.claim(synth_mode::SYNTH_MODE_REALTIME);
        let second = slot.claim(synth_mode::SYNTH_MODE_REALTIME);
        drop(first);
        slot.cancel();
        assert!(second.token.is_cancelled());
    }

    #[test]
    fn rule125_mode_4_is_rejected() {
        let mode = stream_mode(4, &CancellationToken::new());
        assert!(matches!(mode, Err(FfiError::InvalidSynthesisMode)));
    }
}
