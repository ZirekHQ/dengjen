//! Sample buffers, fades and windows, and WAV encoding for synthesized speech.
//! Re-exports `SonicStream` from `libsonic`.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod audio;
mod samples;
mod wave;
mod window;

pub use audio::{Audio, AudioInfo};
pub use libsonic::{SonicError, SonicStream};
pub use samples::AudioSamples;
pub use wave::{write_wave_samples_to_buffer, write_wave_samples_to_file, WaveWriterError};
pub use window::AudioOpsError;
