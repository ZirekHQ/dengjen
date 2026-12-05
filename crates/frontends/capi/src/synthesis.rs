use super::*;
use delivery::delivery_threads;

pub(super) fn _load_voice(config_path_ptr: FfiStr) -> DengjenFFIResult<DengjenVoice> {
    let config_path = required_utf8(config_path_ptr)?;
    init_ort_environment()?;
    let model = load_voice(&PathBuf::from(config_path))?;
    let synth = DengjenSpeechSynthesizer::new(model)?;
    Ok(synth.into())
}

pub(super) fn _cancel(cancel_slot: &Arc<Mutex<Option<CancellationToken>>>) -> DengjenFFIResult<()> {
    let held_token = cancel_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(active_token) = held_token.as_ref() {
        active_token.cancel();
    }
    Ok(())
}

pub(super) struct CancelSlotGuard {
    pub(super) slot: Arc<Mutex<Option<CancellationToken>>>,
    pub(super) token: CancellationToken,
}

impl CancelSlotGuard {
    /// Creates a request's token and, for realtime mode, makes it the one a cancel reaches.
    fn for_request(slot: Arc<Mutex<Option<CancellationToken>>>, mode: i32) -> Self {
        let token = CancellationToken::new();
        if mode == synth_mode::SYNTH_MODE_REALTIME {
            *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(token.clone());
        }
        Self { slot, token }
    }
}

impl Drop for CancelSlotGuard {
    fn drop(&mut self) {
        let mut held_token = self
            .slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let still_owns_slot = held_token
            .as_ref()
            .is_some_and(|current| current.points_to_same_flag(&self.token));
        if still_owns_slot {
            *held_token = None;
        }
    }
}

pub(super) fn _synthesize(
    synth: AssertUnwindSafe<Arc<DengjenSpeechSynthesizer>>,
    cancel_slot: Arc<Mutex<Option<CancellationToken>>>,
    in_flight: Arc<InFlight>,
    text_ptr: FfiStr,
    params: SynthesisParams,
) -> DengjenFFIResult<()> {
    let text = required_utf8(text_ptr)?;
    let Some(callback) = params.callback else {
        return Err(DengjenFFIError::null_pointer("params.callback"));
    };
    // Started before the request takes the cancel slot, so a failure leaves the slot alone.
    let delivery = (params.nonblocking != 0)
        .then(delivery_threads)
        .transpose()?;
    let cancellation = CancelSlotGuard::for_request(cancel_slot, params.mode);
    let Some(delivery) = delivery else {
        return _do_synthesize(synth, cancellation, &in_flight, text, callback, params);
    };

    let report_to_caller = callback;
    let report_user_data = UserDataPtr(params.user_data);
    let worker_guard = in_flight.enter();
    // A panic in synthesis is reported as an error event, so the request still ends with one.
    let job = Box::new(move || {
        let _worker_guard = worker_guard;
        let voice_id = Arc::as_ptr(&_worker_guard.0) as usize;
        let previous_voice = ACTIVE_WORKER_VOICE.with(|id| id.replace(voice_id));
        VOICE_UNLOADED_FROM_OWN_CALLBACK.with(|unloaded| unloaded.set(0));
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            _do_synthesize(
                synth,
                cancellation,
                &_worker_guard.0,
                text,
                callback,
                params,
            )
        }))
        .unwrap_or_else(|payload| {
            Err(DengjenError::InferenceError(format!(
                "synthesis worker panicked: {}",
                panic_message(payload.as_ref())
            ))
            .into())
        });
        if let Err(error) = outcome {
            invoke_callback(
                report_to_caller,
                SynthesisEvent::with_error(error),
                report_user_data,
            );
        }
        ACTIVE_WORKER_VOICE.with(|id| id.set(previous_voice));
        VOICE_UNLOADED_FROM_OWN_CALLBACK.with(|unloaded| unloaded.set(0));
    });
    in_flight.submit(delivery, job)?;
    Ok(())
}

fn _do_synthesize(
    synth: AssertUnwindSafe<Arc<DengjenSpeechSynthesizer>>,
    cancellation: CancelSlotGuard,
    in_flight: &InFlight,
    text: String,
    callback: SpeechSynthesisCallback,
    params: SynthesisParams,
) -> DengjenFFIResult<()> {
    const REALTIME_CHUNK_SIZE: usize = 72;
    const REALTIME_CHUNK_PADDING: usize = 3;

    let output_config = Some(params.as_synth_output_config());
    let user_data = params.user_data;

    let mode = match params.mode {
        synth_mode::SYNTH_MODE_LAZY => StreamMode::Lazy,
        synth_mode::SYNTH_MODE_PARALLEL => StreamMode::Parallel,
        synth_mode::SYNTH_MODE_BATCHED => StreamMode::Batched {
            batch_size: default_batch_size(),
        },
        synth_mode::SYNTH_MODE_REALTIME => StreamMode::Realtime {
            chunk_size: REALTIME_CHUNK_SIZE,
            chunk_padding: REALTIME_CHUNK_PADDING,
            cancel_token: cancellation.token.clone(),
        },
        _ => return Err(DengjenFFIError::invalid_synthesis_mode()),
    };

    let stream = synth
        .synthesize_samples(text, output_config, mode)
        .map_err(DengjenFFIError::from)?;
    iterate_stream(stream, callback, user_data, in_flight)
}

fn iterate_stream(
    stream: impl Iterator<Item = DengjenResult<AudioSamples>> + Send + Sync + 'static,
    callback: SpeechSynthesisCallback,
    user_data: *mut c_void,
    in_flight: &InFlight,
) -> DengjenFFIResult<()> {
    for item in stream {
        if in_flight.is_closing() {
            break;
        }
        let audio = match item {
            Ok(audio) => audio,
            Err(error) => {
                callback(
                    SynthesisEvent::with_error(DengjenFFIError::from(error)),
                    user_data,
                );
                return Ok(());
            }
        };
        let caller_wants_more = callback(
            SynthesisEvent::with_speech(audio.as_wave_bytes()),
            user_data,
        ) == 0;
        if !caller_wants_more {
            return Ok(());
        }
    }
    // The callback unloaded its own voice and may have freed its `user_data`, so FINISHED is not sent.
    if in_flight.was_unloaded_from_its_own_callback() {
        return Ok(());
    }
    callback(SynthesisEvent::with_finished(), user_data);
    Ok(())
}

pub(super) fn _synthesize_to_file(
    synth: AssertUnwindSafe<Arc<DengjenSpeechSynthesizer>>,
    text_ptr: FfiStr,
    params: SynthesisParams,
    out_filename_ptr: FfiStr,
) -> DengjenFFIResult<()> {
    let text = required_utf8(text_ptr)?;
    let out_filename = required_utf8(out_filename_ptr)?;
    synth
        .synthesize_to_file(
            &PathBuf::from(out_filename),
            text,
            Some(params.as_synth_output_config()),
        )
        .map_err(DengjenFFIError::from)
}
