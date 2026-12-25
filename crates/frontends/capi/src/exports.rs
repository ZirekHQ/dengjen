//! The exported C functions. Each reports failure through its `out_error` and does nothing when
//! `out_error` is NULL.

use crate::errors::FfiError;
use crate::events::SynthesisEvent;
use crate::logging::{self, DengjenLogCallback};
use crate::params::{
    read_params, AudioInfo, PiperSynthConfig, SynthesisParams, DENGJEN_ABI_VERSION,
};
use crate::synthesis;
use crate::voices::{self, DengjenVoice, Lease};
use dengjen_tts_core::{DengjenModel, SynthesisConfig};
use ffi_support::{call_with_result, ExternError, FfiStr, IntoFfi};
use std::ffi::{c_char, c_void};
use std::panic::AssertUnwindSafe;

/// A new voice handle, returned to C as a bare pointer; null on failure.
struct VoiceHandle(*mut DengjenVoice);

// SAFETY: the value is a plain pointer, which C receives as `DengjenVoice *`, and the failure
// value is null, the documented failure value of `libdengjenLoadVoiceFromConfigPath`.
unsafe impl IntoFfi for VoiceHandle {
    type Value = *mut DengjenVoice;

    fn ffi_default() -> Self::Value {
        std::ptr::null_mut()
    }

    fn into_ffi_value(self) -> Self::Value {
        self.0
    }
}

/// Borrows the caller's error slot; `None` for NULL, which leaves no way to report an error.
///
/// # Safety
/// If non-null, `out_error` must be valid for writes of an `ExternError` for `'a`.
unsafe fn error_slot<'a>(out_error: *mut ExternError) -> Option<&'a mut ExternError> {
    // SAFETY: the caller's obligation is this function's own `# Safety` doc.
    unsafe { out_error.as_mut() }
}

/// Runs `call`, writing its outcome or its panic to `out_error`.
fn report<R: IntoFfi>(
    out_error: &mut ExternError,
    call: impl FnOnce() -> Result<R, FfiError>,
) -> R::Value {
    call_with_result(out_error, AssertUnwindSafe(call))
}

/// The voice behind `handle`, or `None` after writing why there is none to `out_error`.
fn lease_or_report(handle: *mut DengjenVoice, out_error: &mut ExternError) -> Option<Lease> {
    voices::lease(handle)
        .map_err(|error| *out_error = error.into())
        .ok()
}

/// Borrows an output parameter, or writes NULL_POINTER for `name` to `out_error`.
///
/// # Safety
/// If non-null, `ptr` must be aligned and point to a `T` nothing else accesses for `'a`.
unsafe fn require_mut<'a, T>(
    ptr: *mut T,
    name: &'static str,
    out_error: &mut ExternError,
) -> Option<&'a mut T> {
    // SAFETY: the caller's obligation is this function's own `# Safety` doc.
    let value = unsafe { ptr.as_mut() };
    if value.is_none() {
        *out_error = FfiError::NullPointer(name).into();
    }
    value
}

/// `None` for a null pointer; invalid UTF-8 is an error, never replaced.
fn utf8_or_null(arg: FfiStr<'_>) -> Result<Option<String>, FfiError> {
    match arg.as_opt_str() {
        Some(valid) => Ok(Some(valid.to_owned())),
        None if arg.into_opt_string().is_none() => Ok(None),
        None => Err(FfiError::InvalidUtf8),
    }
}

/// A required text argument: null and invalid UTF-8 are both INVALID_UTF8_SEQUENCE.
fn required_utf8(arg: FfiStr<'_>) -> Result<String, FfiError> {
    utf8_or_null(arg)?.ok_or(FfiError::InvalidUtf8)
}

/// Copies the caller's parameters, or writes why they cannot be read to `out_error`.
///
/// # Safety
/// As for [`read_params`].
unsafe fn params_or_report(
    params_ptr: *const SynthesisParams,
    out_error: &mut ExternError,
) -> Option<SynthesisParams> {
    // SAFETY: the caller's obligation is this function's own `# Safety` doc.
    unsafe { read_params(params_ptr) }
        .map_err(|error| *out_error = error.into())
        .ok()
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "C" fn libdengjenAbiVersion() -> u32 {
    DENGJEN_ABI_VERSION
}

/// Frees a string the library returned, such as `ExternError.message`. NULL does nothing.
///
/// # Safety
/// `string_ptr` must be null or a string this library returned, freed at most once.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenFreeString(string_ptr: *mut c_char) {
    // SAFETY: the caller's obligation is this function's own `# Safety` doc.
    unsafe { ffi_support::destroy_c_string(string_ptr) };
}

/// Frees a config returned by `libdengjenGetPiperDefaultSynthConfig`. NULL does nothing.
///
/// # Safety
/// `synth_config` must be null or a config this library returned, freed at most once.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenFreePiperSynthConfig(synth_config: *mut PiperSynthConfig) {
    if !synth_config.is_null() {
        // SAFETY: the library returns configs through `Box::into_raw`, and the caller frees
        // each once.
        drop(unsafe { Box::from_raw(synth_config) });
    }
}

/// Frees everything `event` owns, including the message behind a non-null `error_ptr`; callers
/// must not free that message separately.
///
/// # Safety
/// `event` must have been passed to a `SpeechSynthesisCallback` by this library, and be freed at
/// most once.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenFreeSynthesisEvent(event: SynthesisEvent) {
    // SAFETY: the caller's obligation is this function's own `# Safety` doc.
    unsafe { event.release() };
}

/// Sets the onnxruntime shared library to load, for builds with the `ort-dylib` feature (the
/// header guards the declaration with `LIBDENGJEN_ORT_DYLIB`). Must precede the first
/// `libdengjenLoadVoiceFromConfigPath`; without it the library is found through `ORT_DYLIB_PATH`
/// and the platform loader search path.
///
/// # Safety
/// `path_ptr` must be null or a NUL-terminated string. `out_error` must be NULL or valid for
/// writes and not accessed by anything else during the call.
#[cfg(feature = "ort-dylib")]
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetOrtDylibPath(path_ptr: FfiStr, out_error: *mut ExternError) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    report(out_error, || {
        let path = utf8_or_null(path_ptr)?.ok_or(FfiError::NullPointer("path_ptr"))?;
        crate::runtime::set_library_path(&path)
    });
}

/// Loads the voice whose config file is at `config_path_ptr`; NULL on failure.
///
/// # Safety
/// `config_path_ptr` must be null or a NUL-terminated string. `out_error` must be NULL or valid
/// for writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenLoadVoiceFromConfigPath(
    config_path_ptr: FfiStr,
    out_error: *mut ExternError,
) -> *mut DengjenVoice {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return std::ptr::null_mut();
    };
    report(out_error, || {
        let config_path = required_utf8(config_path_ptr)?;
        synthesis::load_voice(&config_path).map(VoiceHandle)
    })
}

/// Unloads a voice: stops its running speak requests at their next chunk, waits until no call
/// runs on it, then frees it. A running `libdengjenSpeakToFile` is not stopped: the unload waits
/// for its whole file. Afterwards the handle is stale: every function reports `INVALID_HANDLE`
/// for it, and unloading it again does not wait, even while the first unload is still waiting.
/// NULL does nothing.
///
/// No callback of the voice fires after the first unload returns, with two exceptions that do
/// not wait:
/// - A call from inside a callback of the same voice. The request running that callback sends
///   no further FINISHED or ERROR event.
/// - A call from a callback that would close a cycle of unloads (A's callback unloads B while
///   B's unloads A, or any longer chain). It logs a warning.
///
/// Any handle value is accepted. A handle that is not loaded logs a warning and does nothing,
/// except inside a call on that voice, as described above.
#[no_mangle]
#[allow(non_snake_case)]
pub extern "C" fn libdengjenUnloadDengjenVoice(voice_ptr: *mut DengjenVoice) {
    // The panic hook has already reported it; letting it reach the C caller aborts the process.
    let _ = std::panic::catch_unwind(|| voices::unload(voice_ptr));
}

/// Writes the voice's output format to `audio_info_ptr`.
///
/// # Safety
/// `audio_info_ptr` must be null or valid for writes of an `AudioInfo`. `out_error` must be NULL
/// or valid for writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenGetAudioInfo(
    voice_ptr: *mut DengjenVoice,
    audio_info_ptr: *mut AudioInfo,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return;
    };
    // SAFETY: the caller guarantees a non-null `audio_info_ptr` is valid.
    let Some(audio_info) = (unsafe { require_mut(audio_info_ptr, "audio_info_ptr", out_error) })
    else {
        return;
    };
    report(out_error, || {
        let info = voice.synth.audio_output_info()?;
        *audio_info = AudioInfo {
            sample_rate: info.sample_rate as u32,
            num_channels: info.num_channels as u32,
            sample_width: info.sample_width as u32,
        };
        Ok(())
    });
}

/// Returns the voice's default Piper settings, freed with `libdengjenFreePiperSynthConfig`;
/// NULL on failure, including for a voice without a default config.
///
/// # Safety
/// `out_error` must be NULL or valid for writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenGetPiperDefaultSynthConfig(
    voice_ptr: *mut DengjenVoice,
    out_error: *mut ExternError,
) -> *mut PiperSynthConfig {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return std::ptr::null_mut();
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return std::ptr::null_mut();
    };
    report(out_error, || {
        let config = voice.synth.get_default_synthesis_config()?.ok_or_else(|| {
            FfiError::InvalidConfiguration(
                "voice has no default Piper synthesis config to return".to_string(),
            )
        })?;
        Ok(PiperSynthConfig::from(&config))
    })
}

/// Replaces the voice's fallback synthesis settings with `synth_config`.
///
/// # Safety
/// `out_error` must be NULL or valid for writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetPiperSynthConfig(
    voice_ptr: *mut DengjenVoice,
    synth_config: PiperSynthConfig,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return;
    };
    let config = SynthesisConfig::from(&synth_config);
    report(out_error, || {
        Ok(voice.synth.set_fallback_synthesis_config(&config)?)
    });
}

/// Sets one entry of the voice's generic synthesis parameters. Whether `key` has an effect
/// depends on the voice's backend; an unknown key is stored and ignored.
///
/// # Safety
/// `key_ptr` must be null or a NUL-terminated string. `out_error` must be NULL or valid for
/// writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetSynthesisParameter(
    voice_ptr: *mut DengjenVoice,
    key_ptr: FfiStr,
    value: f32,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return;
    };
    report(out_error, || {
        let key = required_utf8(key_ptr)?;
        let mut config = voice
            .synth
            .get_fallback_synthesis_config()?
            .unwrap_or_default();
        config.parameters.insert(key, value);
        Ok(voice.synth.set_fallback_synthesis_config(&config)?)
    });
}

/// Reads one entry of the voice's generic synthesis parameters into `out_value_ptr`. Returns
/// false, without an error, when the entry is absent.
///
/// # Safety
/// `key_ptr` must be null or a NUL-terminated string, and `out_value_ptr` null or valid for
/// writes of an `f32`. `out_error` must be NULL or valid for writes and not accessed by anything
/// else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenGetSynthesisParameter(
    voice_ptr: *mut DengjenVoice,
    key_ptr: FfiStr,
    out_value_ptr: *mut f32,
    out_error: *mut ExternError,
) -> bool {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return false;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return false;
    };
    // SAFETY: the caller guarantees a non-null `out_value_ptr` is valid.
    let Some(out_value) = (unsafe { require_mut(out_value_ptr, "out_value_ptr", out_error) })
    else {
        return false;
    };
    let found = report(out_error, || {
        let key = required_utf8(key_ptr)?;
        let config = voice
            .synth
            .get_fallback_synthesis_config()?
            .unwrap_or_default();
        let value = config.parameters.get(&key).copied();
        if let Some(value) = value {
            *out_value = value;
        }
        Ok(value.is_some())
    });
    found != 0
}

/// Speaks `text_ptr`, delivering events to `params.callback`. See `SynthesisParams` for the
/// blocking and nonblocking contracts.
///
/// # Safety
/// `text_ptr` must be null or a NUL-terminated string. `params_ptr` must be null or point to a
/// `SynthesisParams` whose `struct_size` is the caller's `sizeof(SynthesisParams)`. `out_error`
/// must be NULL or valid for writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSpeak(
    voice_ptr: *mut DengjenVoice,
    text_ptr: FfiStr,
    params_ptr: *const SynthesisParams,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return;
    };
    // SAFETY: the caller guarantees `params_ptr` meets `read_params`'s contract.
    let Some(params) = (unsafe { params_or_report(params_ptr, out_error) }) else {
        return;
    };
    report(out_error, || {
        synthesis::speak(voice, required_utf8(text_ptr)?, &params)
    });
}

/// Cancels the voice's most recent realtime request, if it has not ended. Other modes cannot be
/// interrupted this way, and a cancelled request still ends with FINISHED.
///
/// # Safety
/// `out_error` must be NULL or valid for writes and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenCancel(
    voice_ptr: *mut DengjenVoice,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return;
    };
    report(out_error, || {
        voice.cancel.cancel();
        Ok(())
    });
}

/// Writes the speech for `text_ptr` to the WAV file `out_filename_ptr`. Returns 1 on success and
/// 0 on failure; `params.callback` is not used.
///
/// # Safety
/// `text_ptr` and `out_filename_ptr` must each be null or a NUL-terminated string. `params_ptr`
/// must be null or point to a `SynthesisParams` whose `struct_size` is the caller's
/// `sizeof(SynthesisParams)`. `out_error` must be NULL or valid for writes and not accessed by
/// anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSpeakToFile(
    voice_ptr: *mut DengjenVoice,
    text_ptr: FfiStr,
    params_ptr: *const SynthesisParams,
    out_filename_ptr: FfiStr,
    out_error: *mut ExternError,
) -> u8 {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return 0;
    };
    let Some(voice) = lease_or_report(voice_ptr, out_error) else {
        return 0;
    };
    // SAFETY: the caller guarantees `params_ptr` meets `read_params`'s contract.
    let Some(params) = (unsafe { params_or_report(params_ptr, out_error) }) else {
        return 0;
    };
    report(out_error, || {
        let text = required_utf8(text_ptr)?;
        let out_path = required_utf8(out_filename_ptr)?;
        synthesis::speak_to_file(&voice, text, &params, &out_path)?;
        Ok(1u8)
    })
}

/// Sends the library's `tracing` events at `max_level` (a `DENGJEN_LOG_*` value) or more severe
/// to `callback`. `target` names the source of the event; `message` is its text and fields,
/// followed by the spans enclosing it. Records that dependencies write through the `log` crate
/// are not sent. Without a callback the library writes no log output.
///
/// Succeeds once per process. Fails with `NULL_POINTER` for a null `callback`,
/// `INVALID_CONFIGURATION` for an unknown `max_level`, and `OPERATION_ERROR` if a callback or
/// another Rust `tracing` subscriber is already installed.
///
/// The library calls `callback` from any of its threads, possibly concurrently. `target` and
/// `message` are valid only until it returns. It must not unwind into the library, and must not
/// call libdengjen or wait for a thread that does. Events raised on its own thread while it runs
/// are dropped.
///
/// # Safety
/// `callback` and `user_data` must stay valid, and usable from any thread, until the process
/// exits. `out_error` must be NULL or valid for writes and not accessed by anything else during
/// the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetLogCallback(
    callback: DengjenLogCallback,
    user_data: *mut c_void,
    max_level: i32,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    report(out_error, || {
        logging::register(callback, user_data, max_level)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    struct PanickingSubscriber;

    impl Subscriber for PanickingSubscriber {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, _: &Event<'_>) {
            panic!("the log sink failed");
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    #[test]
    fn unload_returns_when_logging_its_warning_panics() {
        let unknown = std::ptr::without_provenance_mut(usize::MAX - 1);
        tracing::subscriber::with_default(PanickingSubscriber, || {
            libdengjenUnloadDengjenVoice(unknown);
        });
    }
}
