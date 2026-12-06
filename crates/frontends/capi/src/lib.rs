#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

use dengjen_tts::{
    default_batch_size, synthesis_thread_pool, AudioOutputConfig, DengjenSpeechSynthesizer,
    StreamMode,
};
use dengjen_tts_core::{
    panic_message, AudioSamples, CancellationToken, DengjenError, DengjenModel, DengjenResult,
};
use dengjen_voice_loader::load_voice;
use ffi_support::{call_with_result, define_string_destructor, ErrorCode, ExternError, FfiStr};
use std::collections::VecDeque;
use std::ops::Deref;
use std::os::raw::c_void;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

mod delivery;
mod logging;
mod ort_env;
mod synthesis;
mod unload_waits;

use delivery::{DeliveryThreads, Job};
pub use logging::*;
use ort_env::init_ort_environment;
#[cfg(feature = "ort-dylib")]
use ort_env::set_ort_dylib_path;
#[cfg(test)]
use synthesis::CancelSlotGuard;
use synthesis::{_cancel, _load_voice, _synthesize, _synthesize_to_file};
use unload_waits::UnloadWait;

#[repr(transparent)]
struct UserDataPtr(*mut c_void);

// SAFETY: UserDataPtr wraps an opaque pointer that Rust never dereferences; thread-safety is
// the FFI caller's responsibility, the same as every other raw-pointer FFI parameter.
unsafe impl Send for UserDataPtr {}

pub type SpeechSynthesisCallback = extern "C" fn(SynthesisEvent, *mut c_void) -> u8;

#[inline]
fn invoke_callback(cb: SpeechSynthesisCallback, event: SynthesisEvent, user_data: UserDataPtr) {
    cb(event, user_data.0);
}

define_string_destructor!(_internal_libdengjenFreeString);
ffi_support::implement_into_ffi_by_pointer!(DengjenVoice);
ffi_support::define_box_destructor!(DengjenVoice, _internal_libdengjenUnloadDengjenVoice);
ffi_support::implement_into_ffi_by_pointer!(PiperSynthConfig);
ffi_support::define_box_destructor!(PiperSynthConfig, _internal_libdengjenFreePiperSynthConfig);

static INIT_ORT_ENVIRONMENT: OnceLock<Result<(), String>> = OnceLock::new();

#[cfg(feature = "ort-dylib")]
static ORT_DYLIB_PATH: OnceLock<PathBuf> = OnceLock::new();

// Serializes `libdengjenSetOrtDylibPath` against environment initialization, so a reported success
// always means the path was in place before onnxruntime was loaded.
#[cfg(feature = "ort-dylib")]
static ORT_CONFIG_LOCK: Mutex<()> = Mutex::new(());

pub mod error_codes {
    pub const INVALID_SYNTHESIS_MODE: i32 = 16;
    pub const FAILED_TO_LOAD_RESOURCE: i32 = 17;
    pub const PHONEMIZATION_ERROR: i32 = 18;
    pub const OPERATION_ERROR: i32 = 19;
    pub const INVALID_UTF8_SEQUENCE: i32 = 20;
    pub const UNKNOWN_ERROR: i32 = 21;
    pub const NULL_POINTER: i32 = 22;
    pub const INFERENCE_ERROR: i32 = 23;
    pub const INVALID_CONFIGURATION: i32 = 24;
    pub const UNSUPPORTED_OPERATION: i32 = 25;
}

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

pub const PIPER_SYNTH_CONFIG_NO_SPEAKER: u32 = u32::MAX;

pub struct DengjenVoice {
    synth: AssertUnwindSafe<Arc<DengjenSpeechSynthesizer>>,

    active_cancel_token: Arc<Mutex<Option<CancellationToken>>>,

    in_flight: Arc<InFlight>,
}

impl DengjenVoice {
    fn wrapping(synth: Arc<DengjenSpeechSynthesizer>) -> Self {
        Self {
            active_cancel_token: Arc::new(Mutex::new(None)),
            synth: AssertUnwindSafe(synth),
            in_flight: Arc::new(InFlight::default()),
        }
    }
}

impl Drop for DengjenVoice {
    fn drop(&mut self) {
        // Realtime syntheses stop through the token; every mode stops at the next chunk once
        // `closing` is set, so no nonblocking worker callback fires after unload returns.
        // Unloading from that voice's own callback is the exception; see `iterate_stream`.
        let _ = _cancel(&self.active_cancel_token);
        self.in_flight.close_and_wait();
    }
}

thread_local! {
    static ACTIVE_WORKER_VOICE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static VOICE_UNLOADED_FROM_OWN_CALLBACK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Tracks nonblocking synthesis workers so unloading a voice can stop and drain them.
#[derive(Default)]
struct InFlight {
    closing: AtomicBool,
    running: Mutex<usize>,
    idle: Condvar,
    /// Accepted requests that no thread has started yet.
    queued: Mutex<VecDeque<Job>>,
}

impl InFlight {
    fn submit(self: &Arc<Self>, delivery: &DeliveryThreads, job: Job) -> DengjenResult<()> {
        self.lock_queued().push_back(job);
        let in_flight = Arc::clone(self);
        delivery
            .run(move || {
                in_flight.run_next_queued();
            })
            .inspect_err(|_| drop(self.lock_queued().pop_back()))
    }

    fn lock_queued(&self) -> MutexGuard<'_, VecDeque<Job>> {
        self.queued.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs the oldest queued request, returning whether there was one.
    fn run_next_queued(&self) -> bool {
        // A separate statement, so the lock is released before the job runs.
        let next = self.lock_queued().pop_front();
        next.map(|job| job()).is_some()
    }

    /// Starts the queued requests on a temporary thread, because every delivery thread may be
    /// waiting in an unload.
    fn run_queued_aside(self: &Arc<Self>) {
        if self.lock_queued().is_empty() {
            return;
        }
        let in_flight = Arc::clone(self);
        // If no thread can be started, the requests stay queued for the delivery threads.
        let spawned = std::thread::Builder::new()
            .name("dengjen_unload".to_string())
            .spawn(move || while in_flight.run_next_queued() {});
        if let Err(error) = spawned {
            tracing::warn!("no thread for the requests queued behind an unload: {error}");
        }
    }

    fn enter(self: &Arc<Self>) -> InFlightGuard {
        *self.running.lock().unwrap_or_else(|p| p.into_inner()) += 1;
        InFlightGuard(Arc::clone(self))
    }

    fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    fn identity(&self) -> usize {
        self as *const Self as usize
    }

    fn was_unloaded_from_its_own_callback(&self) -> bool {
        VOICE_UNLOADED_FROM_OWN_CALLBACK.with(std::cell::Cell::get) == self.identity()
    }

    fn close_and_wait(self: &Arc<Self>) {
        self.closing.store(true, Ordering::Release);
        // A callback that unloads its own voice runs on one of its workers; waiting there would
        // never end. Unloading a different voice from a callback still drains that voice.
        let current_voice = ACTIVE_WORKER_VOICE.with(std::cell::Cell::get);
        if current_voice == self.identity() {
            VOICE_UNLOADED_FROM_OWN_CALLBACK.with(|unloaded| unloaded.set(self.identity()));
            return;
        }
        self.run_queued_aside();
        let Some(_wait) = UnloadWait::begin(current_voice, self.identity()) else {
            tracing::warn!("voices are unloading each other from callbacks: not waiting for one");
            return;
        };
        let mut running = self.running.lock().unwrap_or_else(|p| p.into_inner());
        while *running > 0 {
            running = self.idle.wait(running).unwrap_or_else(|p| p.into_inner());
        }
    }
}

struct InFlightGuard(Arc<InFlight>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut running = self.0.running.lock().unwrap_or_else(|p| p.into_inner());
        *running -= 1;
        if *running == 0 {
            self.0.idle.notify_all();
        }
    }
}

impl From<DengjenSpeechSynthesizer> for DengjenVoice {
    fn from(synthesizer: DengjenSpeechSynthesizer) -> Self {
        Self::wrapping(Arc::new(synthesizer))
    }
}

impl Deref for DengjenVoice {
    type Target = DengjenSpeechSynthesizer;

    fn deref(&self) -> &Self::Target {
        &self.synth
    }
}

impl<T> AsRef<T> for DengjenVoice
where
    T: ?Sized,
    <DengjenVoice as Deref>::Target: AsRef<T>,
{
    fn as_ref(&self) -> &T {
        (**self.synth).as_ref()
    }
}

#[derive(Debug)]
pub struct DengjenFFIError(i32, String);

impl DengjenFFIError {
    fn with_code(code: i32, message: impl Into<String>) -> Self {
        Self(code, message.into())
    }

    fn invalid_utf8() -> Self {
        Self::with_code(
            error_codes::INVALID_UTF8_SEQUENCE,
            "input string is not valid UTF-8",
        )
    }

    fn invalid_synthesis_mode() -> Self {
        Self::with_code(
            error_codes::INVALID_SYNTHESIS_MODE,
            "synthesis mode is not a recognized value",
        )
    }

    fn null_pointer(param_name: &str) -> Self {
        Self::with_code(
            error_codes::NULL_POINTER,
            format!("parameter `{param_name}` must not be null"),
        )
    }
}

impl From<DengjenError> for DengjenFFIError {
    fn from(error: DengjenError) -> Self {
        let code = match error.kind() {
            DengjenError::FailedToLoadResource(_) => error_codes::FAILED_TO_LOAD_RESOURCE,
            DengjenError::PhonemizationError(_) => error_codes::PHONEMIZATION_ERROR,
            DengjenError::InferenceError(_) => error_codes::INFERENCE_ERROR,
            DengjenError::InvalidConfiguration(_) => error_codes::INVALID_CONFIGURATION,
            DengjenError::UnsupportedOperation(_) => error_codes::UNSUPPORTED_OPERATION,
            _ => error_codes::OPERATION_ERROR,
        };
        Self::with_code(code, format!("{}{}", error.message(), error.cause_chain()))
    }
}

impl From<DengjenFFIError> for ExternError {
    fn from(error: DengjenFFIError) -> Self {
        ExternError::new_error(ErrorCode::new(error.0), error.1)
    }
}

pub type DengjenFFIResult<T> = Result<T, DengjenFFIError>;

#[repr(C)]
pub struct SynthesisEvent {
    pub event_type: i32,
    pub error_ptr: *mut ExternError,
    pub len: i64,
    pub data: *mut u8,
}

impl SynthesisEvent {
    fn leak_bytes(bytes: Vec<u8>) -> (i64, *mut u8) {
        let boxed: Box<[u8]> = bytes.into_boxed_slice();
        let len = boxed.len() as i64;
        let ptr = Box::into_raw(boxed) as *mut u8;
        (len, ptr)
    }

    fn with_speech(speech: Vec<u8>) -> Self {
        let (len, data) = Self::leak_bytes(speech);
        Self {
            event_type: synth_event::SYNTH_EVENT_SPEECH,
            error_ptr: std::ptr::null_mut(),
            len,
            data,
        }
    }

    fn with_error(error: impl Into<ExternError>) -> Self {
        let (len, data) = Self::leak_bytes(Vec::new());
        Self {
            event_type: synth_event::SYNTH_EVENT_ERROR,
            error_ptr: Box::into_raw(Box::new(error.into())),
            len,
            data,
        }
    }

    fn with_finished() -> Self {
        let (len, data) = Self::leak_bytes(Vec::new());
        Self {
            event_type: synth_event::SYNTH_EVENT_FINISHED,
            error_ptr: std::ptr::null_mut(),
            len,
            data,
        }
    }
}

#[repr(C)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub num_channels: u32,
    pub sample_width: u32,
}

/// Parameters for [`libdengjenSpeak`] and [`libdengjenSpeakToFile`].
///
/// Callers set `struct_size` to `sizeof(SynthesisParams)` as they compiled it. Later library
/// versions only append fields and read them when `struct_size` covers them, so an older caller
/// keeps working.
#[derive(Clone)]
#[repr(C)]
pub struct SynthesisParams {
    pub struct_size: u32,
    pub mode: i32,
    pub rate: u8,
    pub volume: u8,
    pub pitch: u8,
    pub appended_silence_ms: u32,
    pub callback: Option<extern "C" fn(SynthesisEvent, *mut c_void) -> u8>,
    pub nonblocking: u8,

    pub user_data: *mut c_void,
}

// SAFETY: `SynthesisParams` is moved by value to a delivery thread in
// nonblocking mode (see `_synthesize`). Every field but `user_data` is plain data or a bare
// `extern "C" fn` pointer (already Send); `user_data` is an opaque caller-supplied pointer that
// Rust never dereferences — its cross-thread-safety is the FFI caller's contract to uphold, the
// same as every other raw-pointer FFI parameter this crate accepts.
unsafe impl Send for SynthesisParams {}

/// Bumped on any incompatible change to the exported functions or structs. The library never
/// checks it against the caller; a binding that wants the check makes it. Fields appended to
/// [`SynthesisParams`] are covered by `struct_size` instead.
pub const DENGJEN_ABI_VERSION: u32 = 1;

/// The `struct_size` of the first `SynthesisParams` layout, ending at its last field. Fields
/// appended later do not move it, so callers built against this layout stay valid.
const SYNTHESIS_PARAMS_V1_SIZE: u32 =
    (std::mem::offset_of!(SynthesisParams, user_data) + std::mem::size_of::<*mut c_void>()) as u32;

/// # Safety
/// `params_ptr` must be null or point to a `SynthesisParams` whose first field, `struct_size`,
/// is readable and truthfully states how many bytes the caller's struct occupies.
unsafe fn read_params(params_ptr: *const SynthesisParams) -> DengjenFFIResult<SynthesisParams> {
    if params_ptr.is_null() {
        return Err(DengjenFFIError::null_pointer("params"));
    }
    // SAFETY: `struct_size` is the first field and the caller guarantees it is readable.
    let declared = unsafe { params_ptr.cast::<u32>().read_unaligned() };
    if declared < SYNTHESIS_PARAMS_V1_SIZE {
        return Err(DengjenFFIError::with_code(
            error_codes::INVALID_CONFIGURATION,
            format!(
                "params.struct_size is {declared}, but at least {SYNTHESIS_PARAMS_V1_SIZE} bytes \
                 are required; set it to sizeof(SynthesisParams)"
            ),
        ));
    }
    // Only the bytes the caller declared are copied; fields beyond them keep their zero default.
    let readable = (declared as usize).min(std::mem::size_of::<SynthesisParams>());
    let mut params = std::mem::MaybeUninit::<SynthesisParams>::zeroed();
    // SAFETY: the caller vouches that `declared` bytes are readable at `params_ptr`, `readable`
    // never exceeds `declared` or the destination, and an all-zero `SynthesisParams` is valid.
    Ok(unsafe {
        std::ptr::copy_nonoverlapping(
            params_ptr.cast::<u8>(),
            params.as_mut_ptr().cast::<u8>(),
            readable,
        );
        params.assume_init()
    })
}

/// The ABI version this library was built with; bindings compare it with the one they were
/// generated against before making any other call.
#[no_mangle]
#[allow(non_snake_case)]
pub extern "C" fn libdengjenAbiVersion() -> u32 {
    DENGJEN_ABI_VERSION
}

impl SynthesisParams {
    fn as_synth_output_config(&self) -> AudioOutputConfig {
        let &Self {
            rate,
            volume,
            pitch,
            appended_silence_ms,
            ..
        } = self;
        AudioOutputConfig {
            appended_silence_ms: Some(appended_silence_ms),
            pitch: Some(pitch),
            rate: Some(rate),
            volume: Some(volume),
        }
    }
}

#[repr(C)]
pub struct PiperSynthConfig {
    speaker: u32,
    length_scale: f32,
    noise_scale: f32,
    noise_w: f32,
}

impl PiperSynthConfig {
    fn as_piper_synth_config(&self) -> dengjen_tts_piper::PiperSynthesisConfig {
        let &Self {
            speaker,
            length_scale,
            noise_scale,
            noise_w,
        } = self;
        dengjen_tts_piper::PiperSynthesisConfig {
            speaker: (speaker != PIPER_SYNTH_CONFIG_NO_SPEAKER).then(|| i64::from(speaker)),
            length_scale,
            noise_scale,
            noise_w,
        }
    }
}

/// Borrows the caller's error slot; `None` for NULL, which leaves no way to report an error.
///
/// # Safety
/// If non-null, `out_error` must be valid for writes of an `ExternError` for `'a`.
unsafe fn error_slot<'a>(out_error: *mut ExternError) -> Option<&'a mut ExternError> {
    // SAFETY: caller's obligation is this function's own `# Safety` doc.
    unsafe { out_error.as_mut() }
}

/// `None` for a null pointer, an error for invalid UTF-8. `FfiStr::into_opt_string` alone would
/// replace invalid bytes instead of reporting them.
fn utf8_or_null(arg: FfiStr<'_>) -> DengjenFFIResult<Option<String>> {
    match arg.as_opt_str().map(str::to_owned) {
        Some(valid) => Ok(Some(valid)),
        None if arg.into_opt_string().is_none() => Ok(None),
        None => Err(DengjenFFIError::invalid_utf8()),
    }
}

fn required_utf8(arg: FfiStr<'_>) -> DengjenFFIResult<String> {
    utf8_or_null(arg)?.ok_or_else(DengjenFFIError::invalid_utf8)
}

/// Dereferences `ptr` and hands back a shared reference, treating null the way this C ABI
/// expects errors to surface: a `NULL_POINTER` `DengjenFFIError` tagged with `param_name` is
/// written into `out_error` and `None` comes back instead of triggering undefined behavior.
///
/// # Safety
/// If non-null, `ptr` must be well-aligned and point to a live, initialized `T`.
unsafe fn require_ref<'a, T>(
    ptr: *const T,
    param_name: &str,
    out_error: &mut ExternError,
) -> Option<&'a T> {
    // SAFETY: caller's obligation is this function's own `# Safety` doc.
    match unsafe { ptr.as_ref() } {
        Some(value) => Some(value),
        None => {
            *out_error = DengjenFFIError::null_pointer(param_name).into();
            None
        }
    }
}

/// Exclusive-access counterpart of [`require_ref`]; identical null handling.
///
/// # Safety
/// If non-null, `ptr` must be well-aligned, point to a live, initialized `T`, and have no other
/// live reference to it for the duration of `'a`.
unsafe fn require_mut<'a, T>(
    ptr: *mut T,
    param_name: &str,
    out_error: &mut ExternError,
) -> Option<&'a mut T> {
    // SAFETY: caller's obligation is this function's own `# Safety` doc.
    match unsafe { ptr.as_mut() } {
        Some(value) => Some(value),
        None => {
            *out_error = DengjenFFIError::null_pointer(param_name).into();
            None
        }
    }
}

/// # Safety
/// `string_ptr` must be non-null and well-aligned.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenFreeString(string_ptr: *mut std::os::raw::c_char) {
    // SAFETY: this function's own `# Safety` doc is the destructor's contract; nothing else
    // happens to `string_ptr` before the hand-off.
    unsafe { _internal_libdengjenFreeString(string_ptr) };
}

/// # Safety
/// `synth_config` must be non-null and well-aligned.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenFreePiperSynthConfig(synth_config: *mut PiperSynthConfig) {
    // SAFETY: this function's own `# Safety` doc is the destructor's contract; nothing else
    // happens to `synth_config` before the hand-off.
    unsafe { _internal_libdengjenFreePiperSynthConfig(synth_config) };
}

/// # Safety
/// `event` must be a value previously returned by a `SpeechSynthesisCallback` invocation (i.e.
/// built by `SynthesisEvent::with_speech`/`with_error`/`with_finished`), and must be passed to
/// this function at most once. This frees everything `event` owns, including the error message
/// behind a non-null `error_ptr` — callers must not separately free that message.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenFreeSynthesisEvent(event: SynthesisEvent) {
    ffi_support::abort_on_panic::with_abort_on_panic(|| {
        let SynthesisEvent {
            error_ptr,
            data,
            len,
            ..
        } = event;

        // SAFETY: every `SynthesisEvent` constructor builds `data`/`len` via `leak_bytes`, which
        // leaks a `Box<[u8]>` of exactly `len` bytes through `Box::into_raw`. Rebuilding the fat
        // pointer with `slice_from_raw_parts_mut` and handing it straight to `Box::from_raw`
        // reclaims that allocation without first materializing a reference to memory this
        // function doesn't own yet — the caller's one-and-only-free obligation is this
        // function's `# Safety` doc.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len as usize)) });
        if !error_ptr.is_null() {
            // SAFETY: only `with_error` sets a non-null `error_ptr`, via
            // `Box::into_raw(Box::new(..))`; this is that box's one and only reclaim.
            let boxed_error = unsafe { Box::from_raw(error_ptr) };

            // SAFETY: `ExternError`'s `Drop` is a documented no-op (its message is a
            // C-owned string, normally freed by the caller via `libdengjenFreeString`) —
            // a plain `drop` here would leak the message on every real synthesis-error
            // event. `manually_release()` is `ffi_support`'s own way to reclaim it, and
            // this is that box's one and only reclaim (see above), so it's called at
            // most once.
            unsafe { boxed_error.manually_release() };
        }
    });
}

/// Sets the onnxruntime shared library to load, for builds with the `ort-dylib` feature (the header
/// guards the declaration with `LIBDENGJEN_ORT_DYLIB`). Must precede the first
/// `libdengjenLoadVoiceFromConfigPath`; without it the library is found through `ORT_DYLIB_PATH`
/// and the platform loader search path.
///
/// # Safety
/// `path_ptr` must be null or a NUL-terminated string. `out_error` may be NULL; the call then does
/// nothing. Otherwise it must be aligned, initialized, writable and not accessed by anything else
/// during the call.
#[cfg(feature = "ort-dylib")]
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetOrtDylibPath(path_ptr: FfiStr, out_error: *mut ExternError) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    call_with_result(out_error, move || {
        set_ort_dylib_path(utf8_or_null(path_ptr)?)
    })
}

/// # Safety
/// `config_path_ptr` must be null or a NUL-terminated string. `out_error` may be NULL; the call
/// then does nothing and returns the failure value. Otherwise it must be aligned, initialized,
/// writable and not accessed by anything else during the call.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenLoadVoiceFromConfigPath(
    config_path_ptr: FfiStr,
    out_error: *mut ExternError,
) -> *mut DengjenVoice {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return std::ptr::null_mut();
    };
    let load_from_config = move || _load_voice(config_path_ptr);
    call_with_result(out_error, load_from_config)
}

/// Stops running nonblocking synthesis, waits for its workers to finish, then frees the voice.
/// A callback can unload another voice while every worker is busy. If the temporary thread this
/// needs cannot be started, the unload can deadlock.
/// No nonblocking worker fires a callback after this returns, so its `user_data` may be released
/// immediately afterwards, with two exceptions that free the voice without waiting:
/// - A call from inside a nonblocking callback of the same voice. The synthesis running that
///   callback sends no FINISHED event.
/// - A call from a nonblocking callback that would close a cycle of unloads (A's callback
///   unloads B while B's unloads A, or any longer chain). It logs a warning.
///
/// In both cases nonblocking syntheses on the voice can still call back, so keep each one's
/// `user_data` alive until its last event: FINISHED, an error event, or the event for which the
/// callback returns non-zero. A callback that unloads its own voice receives no FINISHED. This
/// request fires no further callback after that callback returns, so its `user_data` is safe to
/// release then. A `user_data` shared with other requests must stay alive until each of them has
/// ended.
///
/// Blocking calls (`libdengjenSpeak` with `nonblocking == 0`, and `libdengjenSpeakToFile`) are
/// not waited for. Do not unload a voice while one runs on it, including from its own callback.
///
/// # Safety
/// `voice_ptr` must be non-null and well-aligned, and no other call may use the voice
/// concurrently with or after this one.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenUnloadDengjenVoice(voice_ptr: *mut DengjenVoice) {
    // SAFETY: this function's own `# Safety` doc is the destructor's contract; nothing else
    // happens to `voice_ptr` before the hand-off.
    unsafe { _internal_libdengjenUnloadDengjenVoice(voice_ptr) };
}

/// # Safety
/// If non-null, `voice_ptr` and `audio_info_ptr` must each be well-aligned and point to a valid
/// `DengjenVoice`/`AudioInfo`. Either being null is handled gracefully: a NULL_POINTER error is
/// written to `out_error` and `audio_info_ptr` is left untouched. `out_error` may be NULL; the
/// call then does nothing.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenGetAudioInfo(
    voice_ptr: *mut DengjenVoice,
    audio_info_ptr: *mut AudioInfo,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return;
    };

    // SAFETY: `audio_info_ptr` carries this function's own non-null-or-valid contract.
    let Some(audio_info) = (unsafe { require_mut(audio_info_ptr, "audio_info_ptr", out_error) })
    else {
        return;
    };
    let mut out = AssertUnwindSafe(audio_info);
    call_with_result(out_error, move || match voice.audio_output_info() {
        Ok(info) => {
            out.sample_rate = info.sample_rate as u32;
            out.num_channels = info.num_channels as u32;
            out.sample_width = info.sample_width as u32;
            Ok(())
        }
        Err(e) => Err(DengjenFFIError::from(e)),
    })
}

/// # Safety
/// If non-null, `voice_ptr` must be well-aligned and point to a valid `DengjenVoice`. Passing
/// null is handled gracefully: a NULL_POINTER error is written to `out_error` and a null pointer
/// is returned. `out_error` may be NULL; the call then does nothing and returns the failure value.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenGetPiperDefaultSynthConfig(
    voice_ptr: *mut DengjenVoice,
    out_error: *mut ExternError,
) -> *mut PiperSynthConfig {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return std::ptr::null_mut();
    };
    call_with_result(out_error, move || {
        let config = voice
            .get_default_synthesis_config()
            .map_err(DengjenFFIError::from)?
            .ok_or_else(|| {
                DengjenFFIError::with_code(
                    error_codes::INVALID_CONFIGURATION,
                    "voice has no default Piper synthesis config to return",
                )
            })?;
        let piper_config = dengjen_tts_piper::PiperSynthesisConfig::from(&config);
        Ok::<_, DengjenFFIError>(PiperSynthConfig {
            speaker: piper_config
                .speaker
                .map_or(PIPER_SYNTH_CONFIG_NO_SPEAKER, |sid| sid as u32),
            length_scale: piper_config.length_scale,
            noise_scale: piper_config.noise_scale,
            noise_w: piper_config.noise_w,
        })
    })
}

/// # Safety
/// If non-null, `voice_ptr` must be well-aligned and point to a valid `DengjenVoice`. Passing
/// null is handled gracefully: a NULL_POINTER error is written to `out_error`. `out_error` may be
/// NULL; the call then does nothing.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetPiperSynthConfig(
    voice_ptr: *mut DengjenVoice,
    synth_config: PiperSynthConfig,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return;
    };
    let new_config = dengjen_tts_core::SynthesisConfig::from(&synth_config.as_piper_synth_config());
    call_with_result(out_error, move || {
        voice
            .set_fallback_synthesis_config(&new_config)
            .map_err(DengjenFFIError::from)
    })
}

/// Sets a single named entry in the voice's generic synthesis `parameters` map. This is an
/// additive escape hatch alongside the named-field setters (e.g. [`libdengjenSetPiperSynthConfig`]):
/// `key` may be any string, but whether it has any effect depends on the loaded backend — a
/// backend that doesn't recognize `key` silently ignores it. Piper only recognizes
/// `length_scale`, `noise_scale`, and `noise_w`; Kokoro ignores all three (it has no tunable
/// synthesis parameters).
///
/// # Safety
/// If non-null, `voice_ptr` must be well-aligned and point to a valid `DengjenVoice`. `key_ptr`
/// must be null or a NUL-terminated C string for the duration of this call; null or invalid UTF-8
/// is reported as INVALID_UTF8_SEQUENCE. Passing a null
/// `voice_ptr` is handled gracefully: a NULL_POINTER error is written to `out_error`. `out_error`
/// may be NULL; the call then does nothing.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSetSynthesisParameter(
    voice_ptr: *mut DengjenVoice,
    key_ptr: FfiStr,
    value: f32,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return;
    };
    call_with_result(out_error, move || {
        let key = required_utf8(key_ptr)?;
        let mut config = voice
            .get_fallback_synthesis_config()
            .map_err(DengjenFFIError::from)?
            .unwrap_or_default();
        config.parameters.insert(key, value);
        voice
            .set_fallback_synthesis_config(&config)
            .map_err(DengjenFFIError::from)
    })
}

/// Reads a single named entry from the voice's generic synthesis `parameters` map — the
/// read-side counterpart to [`libdengjenSetSynthesisParameter`]. Returns `true` and writes
/// `*out_value_ptr` if `key` is present in the voice's current generic parameters map; returns
/// `false` (not an error) if `key` is absent, or if the loaded backend has no synthesis config
/// at all (e.g. Kokoro).
///
/// # Safety
/// If non-null, `voice_ptr` and `out_value_ptr` must each be well-aligned and point to a valid
/// `DengjenVoice`/`f32`. `key_ptr` must be null or a NUL-terminated C string for the duration of
/// this call; null or invalid UTF-8 is reported as INVALID_UTF8_SEQUENCE. Either `voice_ptr` or
/// `out_value_ptr` being null is handled gracefully: a NULL_POINTER error is written to
/// `out_error`, `false` is returned, and `out_value_ptr` (if non-null) is left untouched.
/// `out_error` may be NULL; the call then does nothing and returns the failure value.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenGetSynthesisParameter(
    voice_ptr: *mut DengjenVoice,
    key_ptr: FfiStr,
    out_value_ptr: *mut f32,
    out_error: *mut ExternError,
) -> bool {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return false;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return false;
    };

    // SAFETY: `out_value_ptr` carries this function's own non-null-or-valid contract.
    let Some(out_value) = (unsafe { require_mut(out_value_ptr, "out_value_ptr", out_error) })
    else {
        return false;
    };
    let mut out_value = AssertUnwindSafe(out_value);
    (call_with_result(out_error, move || {
        let key = required_utf8(key_ptr)?;
        let config = voice
            .get_fallback_synthesis_config()
            .map_err(DengjenFFIError::from)?
            .unwrap_or_default();
        match config.parameters.get(&key) {
            Some(value) => {
                **out_value = *value;
                Ok::<_, DengjenFFIError>(true)
            }
            None => Ok(false),
        }
    }) as u8)
        != 0
}

/// # Safety
/// If non-null, `voice_ptr` must be well-aligned and point to a valid `DengjenVoice`. Passing
/// null is handled gracefully: a NULL_POINTER error is written to `out_error`. A null
/// `params_ptr`, or a null callback in it, is handled the same way — this call has no other way
/// to report results. `(*params_ptr).struct_size` must be the caller's
/// `sizeof(SynthesisParams)`. `out_error` may be NULL; the call then does nothing.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSpeak(
    voice_ptr: *mut DengjenVoice,
    text_ptr: FfiStr,
    params_ptr: *const SynthesisParams,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return;
    };
    // SAFETY: `params_ptr` carries this function's own null-or-valid `struct_size` contract.
    let params = match unsafe { read_params(params_ptr) } {
        Ok(params) => params,
        Err(error) => {
            *out_error = error.into();
            return;
        }
    };
    let owned_synth = AssertUnwindSafe(Arc::clone(&voice.synth));
    let owned_cancel_slot = Arc::clone(&voice.active_cancel_token);
    let in_flight = Arc::clone(&voice.in_flight);
    call_with_result(out_error, move || {
        _synthesize(owned_synth, owned_cancel_slot, in_flight, text_ptr, params)
    })
}

/// # Safety
/// If non-null, `voice_ptr` must be well-aligned and point to a valid `DengjenVoice`. Passing
/// null is handled gracefully: a NULL_POINTER error is written to `out_error`. `out_error` may be
/// NULL; the call then does nothing.
///
/// This is meant to be called from a different thread than the one running `libdengjenSpeak` —
/// cross-thread cancellation is the entire purpose. Because of that, the caller must guarantee
/// the same voice is not torn down via `libdengjenUnloadDengjenVoice` while, or immediately
/// after, this call is in flight; racing the two is a use-after-free only the caller can avoid.
///
/// # Behaviour
/// - Has no effect unless a realtime-mode synthesis is running on this voice, or one has been
///   accepted in nonblocking mode and has not started yet; lazy and parallel syntheses cannot
///   be interrupted this way.
/// - Only the most recently requested realtime synthesis on this voice is reachable. If
///   nonblocking mode accepted two realtime syntheses concurrently, the earlier one cannot be
///   cancelled from here.
/// - The streaming callback still receives `SYNTH_EVENT_FINISHED` after a successful
///   cancellation — the callback sequence alone can't tell a cancelled stream from one that ran
///   to completion.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenCancel(
    voice_ptr: *mut DengjenVoice,
    out_error: *mut ExternError,
) {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return;
    };
    call_with_result(out_error, || _cancel(&voice.active_cancel_token))
}

/// # Safety
/// If non-null, `voice_ptr` must be well-aligned and point to a valid `DengjenVoice`. Passing
/// null is handled gracefully: a NULL_POINTER error is written to `out_error` and `0` is
/// returned. A null `params_ptr` is handled the same way, and `(*params_ptr).struct_size` must
/// be the caller's `sizeof(SynthesisParams)`. `out_error` may be NULL; the call then does nothing
/// and returns the failure value.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn libdengjenSpeakToFile(
    voice_ptr: *mut DengjenVoice,
    text_ptr: FfiStr,
    params_ptr: *const SynthesisParams,
    out_filename_ptr: FfiStr,
    out_error: *mut ExternError,
) -> u8 {
    // SAFETY: the caller guarantees a non-null `out_error` is valid, per this function's `# Safety` doc.
    let Some(out_error) = (unsafe { error_slot(out_error) }) else {
        return 0;
    };
    // SAFETY: `voice_ptr` carries this function's own non-null-or-valid contract.
    let Some(voice) = (unsafe { require_ref(voice_ptr, "voice_ptr", out_error) }) else {
        return 0;
    };
    // SAFETY: `params_ptr` carries this function's own null-or-valid `struct_size` contract.
    let params = match unsafe { read_params(params_ptr) } {
        Ok(params) => params,
        Err(error) => {
            *out_error = error.into();
            return 0;
        }
    };
    let owned_synth = AssertUnwindSafe(Arc::clone(&voice.synth));
    call_with_result(out_error, move || {
        _synthesize_to_file(owned_synth, text_ptr, params, out_filename_ptr)?;
        Ok::<u8, DengjenFFIError>(1)
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod abi_struct_tests;

#[cfg(test)]
mod ffi_flow_tests;

#[cfg(all(test, feature = "ort-dylib"))]
mod ort_dylib_tests;
