//! The plain-data structs of the C API, and how a caller's `SynthesisParams` is read.

use crate::errors::FfiError;
use crate::events::SynthesisEvent;
use dengjen_tts::AudioOutputConfig;
use dengjen_tts_core::SynthesisConfig;
use dengjen_tts_piper::PiperSynthesisConfig;
use std::ffi::c_void;
use std::mem::{offset_of, size_of, MaybeUninit};

/// The `PiperSynthConfig.speaker` value for "no speaker id".
pub const PIPER_SYNTH_CONFIG_NO_SPEAKER: u32 = u32::MAX;

/// Bumped on any incompatible change to the exported functions or structs. The library never
/// checks it against the caller. Fields appended to [`SynthesisParams`] are covered by
/// `struct_size` instead.
pub const DENGJEN_ABI_VERSION: u32 = 1;

/// Piper synthesis settings. The values are not range-checked.
#[repr(C)]
pub struct PiperSynthConfig {
    speaker: u32,
    length_scale: f32,
    noise_scale: f32,
    noise_w: f32,
}

ffi_support::implement_into_ffi_by_pointer!(PiperSynthConfig);

impl From<&PiperSynthConfig> for SynthesisConfig {
    fn from(config: &PiperSynthConfig) -> Self {
        let piper = PiperSynthesisConfig {
            speaker: (config.speaker != PIPER_SYNTH_CONFIG_NO_SPEAKER)
                .then(|| i64::from(config.speaker)),
            length_scale: config.length_scale,
            noise_scale: config.noise_scale,
            noise_w: config.noise_w,
        };
        SynthesisConfig::from(&piper)
    }
}

impl From<&SynthesisConfig> for PiperSynthConfig {
    fn from(config: &SynthesisConfig) -> Self {
        let piper = PiperSynthesisConfig::from(config);
        Self {
            speaker: piper
                .speaker
                .map_or(PIPER_SYNTH_CONFIG_NO_SPEAKER, |id| id as u32),
            length_scale: piper.length_scale,
            noise_scale: piper.noise_scale,
            noise_w: piper.noise_w,
        }
    }
}

#[repr(C)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub num_channels: u32,
    pub sample_width: u32,
}

/// Parameters for `libdengjenSpeak` and `libdengjenSpeakToFile`.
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

// SAFETY: every field but `user_data` is plain data or an `extern "C" fn`. The library never
// dereferences `user_data`; making it usable from the delivery threads is the caller's contract.
unsafe impl Send for SynthesisParams {}

impl SynthesisParams {
    pub(crate) fn output_config(&self) -> AudioOutputConfig {
        AudioOutputConfig {
            appended_silence_ms: Some(self.appended_silence_ms),
            pitch: Some(self.pitch),
            rate: Some(self.rate),
            volume: Some(self.volume),
        }
    }
}

/// The `struct_size` of the first `SynthesisParams` layout, ending at its last field. Fields
/// appended later do not move it.
const SYNTHESIS_PARAMS_V1_SIZE: u32 =
    (offset_of!(SynthesisParams, user_data) + size_of::<*mut c_void>()) as u32;

/// Copies the caller's parameters. Only the bytes its `struct_size` declares are read; fields
/// beyond them stay zero.
///
/// # Safety
/// `params` must be null or point to a `SynthesisParams` whose first field, `struct_size`, is
/// readable and truthfully states how many bytes the caller's struct occupies.
pub(crate) unsafe fn read_params(
    params: *const SynthesisParams,
) -> Result<SynthesisParams, FfiError> {
    if params.is_null() {
        return Err(FfiError::NullPointer("params"));
    }
    // SAFETY: `struct_size` is the first field, and the caller guarantees it is readable.
    let declared = unsafe { params.cast::<u32>().read_unaligned() };
    if declared < SYNTHESIS_PARAMS_V1_SIZE {
        return Err(FfiError::InvalidConfiguration(format!(
            "params.struct_size is {declared}, but at least {SYNTHESIS_PARAMS_V1_SIZE} bytes are \
             required; set it to sizeof(SynthesisParams)"
        )));
    }
    let readable = (declared as usize).min(size_of::<SynthesisParams>());
    let mut copy = MaybeUninit::<SynthesisParams>::zeroed();
    // SAFETY: the caller vouches for `declared` readable bytes, `readable` exceeds neither them
    // nor the destination, and an all-zero `SynthesisParams` is a valid value.
    Ok(unsafe {
        std::ptr::copy_nonoverlapping(
            params.cast::<u8>(),
            copy.as_mut_ptr().cast::<u8>(),
            readable,
        );
        copy.assume_init()
    })
}
