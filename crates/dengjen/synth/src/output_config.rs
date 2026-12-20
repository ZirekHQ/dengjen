//! Output settings: speed, volume, pitch and appended silence (RULE-034, RULE-035, RULE-217).

use dengjen_audio_ops::SonicStream;
use dengjen_tts_core::{AudioInfo, DengjenError, DengjenResult};

const SPEED: ParamRange = ParamRange { min: 0.5, max: 5.5 };
const VOLUME: ParamRange = ParamRange { min: 0.0, max: 1.0 };
const PITCH: ParamRange = ParamRange { min: 0.5, max: 1.5 };

/// Upper bound for [`AudioOutputConfig::appended_silence_ms`], rejected with
/// [`DengjenError::InvalidConfiguration`] above it.
pub const MAX_APPENDED_SILENCE_MS: u32 = 60_000;
const MAX_SILENCE_SAMPLES: usize = 64 * 1024 * 1024;

struct ParamRange {
    min: f32,
    max: f32,
}

impl ParamRange {
    /// The value `percent` of the way through the range. Percentages above 100 count as 100.
    fn at(&self, percent: u8) -> f32 {
        f32::from(percent.min(100)) / 100.0 * (self.max - self.min) + self.min
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AudioFormat {
    pub(crate) sample_rate: usize,
    pub(crate) num_channels: usize,
}

impl From<&AudioInfo> for AudioFormat {
    fn from(info: &AudioInfo) -> Self {
        Self {
            sample_rate: info.sample_rate,
            num_channels: info.num_channels,
        }
    }
}

/// Changes applied to synthesized speech. A field left `None` changes nothing.
#[derive(Clone)]
pub struct AudioOutputConfig {
    /// Speed in percent, 0 to 100, for 0.5 to 5.5 times the voice's own speed.
    pub rate: Option<u8>,
    /// Volume in percent, 0 to 100, of the voice's own volume. 0 is silence.
    pub volume: Option<u8>,
    /// Pitch in percent, 0 to 100, for 0.5 to 1.5 times the voice's own pitch.
    pub pitch: Option<u8>,
    /// Silence after each sentence, in milliseconds at the voice's own speed: `rate` scales it.
    /// At most [`MAX_APPENDED_SILENCE_MS`].
    pub appended_silence_ms: Option<u32>,
}

impl AudioOutputConfig {
    pub(crate) fn is_muted(&self) -> bool {
        self.volume == Some(0)
    }

    pub(crate) fn open_sonic(&self, format: AudioFormat) -> DengjenResult<SonicStream> {
        let (rate, channels) = sonic_dimensions(format, 0)?;
        let mut stream = SonicStream::new(rate, channels).map_err(sonic_error)?;
        if let Some(percent) = self.rate {
            stream.set_speed(SPEED.at(percent));
        }
        if let Some(percent) = self.volume.filter(|_| !self.is_muted()) {
            stream.set_volume(VOLUME.at(percent));
        }
        if let Some(percent) = self.pitch {
            stream.set_pitch(PITCH.at(percent));
        }
        Ok(stream)
    }
}

/// The sample rate and channel count for Sonic, once `sample_count` samples are known to fit its
/// 32-bit signed limits.
pub(crate) fn sonic_dimensions(
    format: AudioFormat,
    sample_count: usize,
) -> DengjenResult<(u32, u32)> {
    let fit = |value: usize, what: &str| {
        i32::try_from(value)
            .map(i32::unsigned_abs)
            .map_err(|_| sonic_error(format_args!("{what} is out of range")))
    };
    let frames = sample_count
        .checked_div(format.num_channels)
        .ok_or_else(|| sonic_error("audio has zero channels"))?;
    let rate = fit(format.sample_rate, "sample rate")?;
    let channels = fit(format.num_channels, "channel count")?;
    fit(frames, "frame count")?;
    Ok((rate, channels))
}

pub(crate) fn sonic_error(why: impl std::fmt::Display) -> DengjenError {
    DengjenError::OperationError(format!("Sonic Error: {why}"))
}

/// Zero samples lasting `time_ms`, before any speed change.
pub(crate) fn silence(time_ms: u32, format: AudioFormat) -> DengjenResult<Vec<f32>> {
    if time_ms > MAX_APPENDED_SILENCE_MS {
        return Err(DengjenError::InvalidConfiguration(format!(
            "appended_silence_ms {time_ms} exceeds the maximum of {MAX_APPENDED_SILENCE_MS}"
        )));
    }
    (time_ms as usize)
        .checked_mul(format.sample_rate)
        .and_then(|product| product.checked_mul(format.num_channels))
        .map(|product| product / 1000)
        .filter(|&count| count <= MAX_SILENCE_SAMPLES)
        .map(|count| vec![0.0; count])
        .ok_or_else(|| {
            DengjenError::InvalidConfiguration(
                "appended silence exceeds the maximum sample budget".to_string(),
            )
        })
}
