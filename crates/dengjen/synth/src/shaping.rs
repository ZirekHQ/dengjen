//! The one path from a model's samples to finished audio, for every stream mode (RULE-036,
//! RULE-173, RULE-217).

use dengjen_audio_ops::SonicStream;
use dengjen_tts_core::{Audio, AudioSamples, DengjenAudioResult, DengjenResult};

use crate::output_config::{
    silence, sonic_dimensions, sonic_error, AudioFormat, AudioOutputConfig,
};

/// Amplitude, as a fraction of full scale, up to which a sentence's tail counts as silence.
const TRAILING_SILENCE_THRESHOLD: f32 = 0.015;
const TAIL_FADE_MS: usize = 5;

/// Shapes a whole sentence and appends the configured silence.
pub(crate) fn shape_sentence(
    mut audio: Audio,
    config: Option<&AudioOutputConfig>,
) -> DengjenAudioResult {
    let format = AudioFormat::from(&audio.info);
    let mut shaper = SentenceShaper::new(format, config);
    shaper.hold(audio.samples.take());
    audio.samples = shaper.finish()?;
    if let Some(silence) = appended_silence(format, config)? {
        audio.samples.merge(silence);
    }
    Ok(audio)
}

/// The silence that follows each sentence, or `None` when the settings ask for none.
pub(crate) fn appended_silence(
    format: AudioFormat,
    config: Option<&AudioOutputConfig>,
) -> DengjenResult<Option<AudioSamples>> {
    let Some((config, time_ms)) = config.and_then(|c| c.appended_silence_ms.map(|ms| (c, ms)))
    else {
        return Ok(None);
    };
    let mut effects = Effects::new(format, config);
    effects.write(&silence(time_ms, format)?)?;
    effects.finish().map(|samples| Some(samples.into()))
}

/// Shapes one sentence that arrives whole or in chunks.
///
/// Sonic keeps state between writes, so a sentence uses one shaper from its first sample to its
/// last.
pub(crate) struct SentenceShaper<'a> {
    tail: Tail,
    effects: Option<Effects<'a>>,
}

impl<'a> SentenceShaper<'a> {
    pub(crate) fn new(format: AudioFormat, config: Option<&'a AudioOutputConfig>) -> Self {
        Self {
            tail: Tail::new(format),
            effects: config.map(|config| Effects::new(format, config)),
        }
    }

    /// Adds the sentence's next samples.
    pub(crate) fn hold(&mut self, samples: Vec<f32>) {
        self.tail.hold(samples);
    }

    /// Returns the shaped audio that no later sample can change, which may be empty.
    pub(crate) fn release(&mut self) -> DengjenResult<AudioSamples> {
        let settled = self.tail.release();
        match &mut self.effects {
            None => Ok(settled.into()),
            Some(effects) => {
                effects.write(&settled)?;
                Ok(effects.read().into())
            }
        }
    }

    /// Ends the sentence and returns the rest of its shaped audio.
    pub(crate) fn finish(self) -> DengjenResult<AudioSamples> {
        let rest = self.tail.finish();
        match self.effects {
            None => Ok(rest),
            Some(mut effects) => {
                effects.write(rest.as_slice())?;
                effects.finish().map(AudioSamples::from)
            }
        }
    }
}

/// Holds back the samples that the end of the sentence may still trim or fade.
struct Tail {
    held: Vec<f32>,
    /// Length of `held` up to its last audible frame, as of the last release.
    audible_len: usize,
    /// Length of `held` that a release has already searched, in whole frames.
    searched_len: usize,
    num_channels: usize,
    /// A multiple of `num_channels`, so a release never splits a frame.
    fade_len: usize,
}

impl Tail {
    fn new(format: AudioFormat) -> Self {
        let fade_frames = format.sample_rate.saturating_mul(TAIL_FADE_MS) / 1000;
        Self {
            held: Vec::new(),
            audible_len: 0,
            searched_len: 0,
            num_channels: format.num_channels,
            fade_len: fade_frames.saturating_mul(format.num_channels),
        }
    }

    fn hold(&mut self, samples: Vec<f32>) {
        if self.held.is_empty() {
            self.held = samples;
        } else {
            self.held.extend(samples);
        }
    }

    fn release(&mut self) -> Vec<f32> {
        self.search_new_samples();
        let settled = self.audible_len.saturating_sub(self.fade_len);
        self.audible_len -= settled;
        self.searched_len -= settled;
        self.held.drain(..settled).collect()
    }

    fn search_new_samples(&mut self) {
        let unsearched = self.unsearched().to_vec();
        let partial_frame = unsearched.len() % self.num_channels.max(1);
        let whole_frames = unsearched.len() - partial_frame;
        let audible = self.trimmed(unsearched).len();
        if audible > 0 {
            self.audible_len = self.searched_len + audible;
        }
        self.searched_len += whole_frames;
    }

    /// The held samples that the next release has to search.
    fn unsearched(&self) -> &[f32] {
        self.held.get(self.searched_len..).unwrap_or_default()
    }

    fn finish(mut self) -> AudioSamples {
        let held = std::mem::take(&mut self.held);
        let mut rest = self.trimmed(held);
        rest.fade_out(self.fade_len);
        rest
    }

    fn trimmed(&self, samples: Vec<f32>) -> AudioSamples {
        let mut samples = AudioSamples::from(samples);
        samples.trim_trailing_silence(TRAILING_SILENCE_THRESHOLD, self.num_channels);
        samples
    }
}

/// Applies speed, volume and pitch.
///
/// Sonic opens on the first sample, so a sentence without audio never fails for its format.
struct Effects<'a> {
    config: &'a AudioOutputConfig,
    format: AudioFormat,
    stream: Option<SonicStream>,
    has_output: bool,
}

impl<'a> Effects<'a> {
    fn new(format: AudioFormat, config: &'a AudioOutputConfig) -> Self {
        Self {
            config,
            format,
            stream: None,
            has_output: false,
        }
    }

    fn write(&mut self, samples: &[f32]) -> DengjenResult<()> {
        if samples.is_empty() {
            return Ok(());
        }
        sonic_dimensions(self.format, samples.len())?;
        let stream = match &mut self.stream {
            Some(stream) => stream,
            None => self.stream.insert(self.config.open_sonic(self.format)?),
        };
        stream.write_f32(samples);
        Ok(())
    }

    fn read(&mut self) -> Vec<f32> {
        let Some(stream) = &mut self.stream else {
            return Vec::new();
        };
        let mut output = stream.read_f32(stream.available_frames());
        self.has_output |= !output.is_empty();
        if self.config.is_muted() {
            output.fill(0.0);
        }
        output
    }

    /// Fails when the sentence had audio but Sonic returned none of it, which happens when a
    /// sentence of a sample or two is sped up.
    fn finish(mut self) -> DengjenResult<Vec<f32>> {
        if let Some(stream) = &mut self.stream {
            stream.flush();
        }
        let rest = self.read();
        if self.stream.is_some() && !self.has_output {
            return Err(sonic_error(
                "failed to apply audio config. Invalid parameter value for rate, volume, or pitch",
            ));
        }
        Ok(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::Tail;
    use crate::output_config::AudioFormat;

    /// Searching all held audio again would make a stream quadratic in its quiet start.
    #[test]
    fn rule173_each_release_searches_only_the_newest_chunk() {
        const CHUNK_LEN: usize = 100;
        let format = AudioFormat {
            sample_rate: 1000,
            num_channels: 1,
        };
        let mut tail = Tail::new(format);
        for _ in 0..50 {
            tail.hold(vec![0.001; CHUNK_LEN]);
            assert_eq!(tail.unsearched().len(), CHUNK_LEN);
            assert!(tail.release().is_empty());
        }
    }
}
