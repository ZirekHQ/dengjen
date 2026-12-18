use crate::wave::fail;
use crate::{write_wave_samples_to_file, AudioSamples, WaveWriterError};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct AudioInfo {
    pub sample_rate: usize,
    pub num_channels: usize,
    pub sample_width: usize,
}

/// Synthesized samples with their format and, when measured, the inference time.
#[derive(Debug, Clone)]
#[must_use]
pub struct Audio {
    pub samples: AudioSamples,
    pub info: AudioInfo,
    pub inference_ms: Option<f32>,
}

impl Audio {
    /// Audio with one channel and 16-bit samples.
    pub fn new(samples: AudioSamples, sample_rate: usize, inference_ms: Option<f32>) -> Self {
        Self {
            samples,
            info: AudioInfo {
                sample_rate,
                num_channels: 1,
                sample_width: 2,
            },
            inference_ms,
        }
    }

    pub fn into_vec(self) -> Vec<f32> {
        self.samples.into_vec()
    }

    pub fn as_wave_bytes(&self) -> Vec<u8> {
        self.samples.as_wave_bytes()
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Duration of the whole frames in milliseconds. Returns 0 without a whole frame or with a
    /// sample rate of 0.
    pub fn duration_ms(&self) -> f32 {
        let frames = self.len() / self.info.num_channels.max(1);
        if frames == 0 || self.info.sample_rate == 0 {
            return 0.0;
        }
        frames as f32 / self.info.sample_rate as f32 * 1000.0
    }

    pub fn inference_ms(&self) -> Option<f32> {
        self.inference_ms
    }

    /// Inference time divided by duration, or `None` without a measured inference time.
    /// Returns 0 for audio with no duration.
    pub fn real_time_factor(&self) -> Option<f32> {
        let inference_ms = self.inference_ms?;
        let duration_ms = self.duration_ms();
        if duration_ms == 0.0 {
            return Some(0.0);
        }
        Some(inference_ms / duration_ms)
    }

    /// Saves the audio as a WAV file, with the format limits of
    /// [`write_wave_samples_to_file`]. Also returns an error when the sample rate, channel count
    /// or sample width does not fit in 32 bits.
    pub fn save_to_file(&self, filename: &Path) -> Result<(), WaveWriterError> {
        let sample_rate = header_field("sample rate", self.info.sample_rate)?;
        let num_channels = header_field("channel count", self.info.num_channels)?;
        let sample_width = header_field("sample width", self.info.sample_width)?;
        write_wave_samples_to_file(
            filename,
            self.samples.to_i16_vec().iter(),
            sample_rate,
            num_channels,
            sample_width,
        )
    }
}

fn header_field(name: &str, value: usize) -> Result<u32, WaveWriterError> {
    u32::try_from(value).map_err(|_| {
        fail(format!(
            "unsupported {name} {value}: the value does not fit in 32 bits"
        ))
    })
}

impl IntoIterator for Audio {
    type Item = f32;
    type IntoIter = std::vec::IntoIter<f32>;

    fn into_iter(self) -> Self::IntoIter {
        self.samples.into_iter()
    }
}
