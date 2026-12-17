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

    /// Duration in milliseconds. Assumes one channel: divides the sample count by `sample_rate`.
    pub fn duration_ms(&self) -> f32 {
        self.len() as f32 / self.info.sample_rate as f32 * 1000.0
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

    pub fn save_to_file(&self, filename: &Path) -> Result<(), WaveWriterError> {
        write_wave_samples_to_file(
            filename,
            self.samples.to_i16_vec().iter(),
            self.info.sample_rate as u32,
            self.info.num_channels as u32,
            self.info.sample_width as u32,
        )
    }
}

impl IntoIterator for Audio {
    type Item = f32;
    type IntoIter = std::vec::IntoIter<f32>;

    fn into_iter(self) -> Self::IntoIter {
        self.samples.into_iter()
    }
}
