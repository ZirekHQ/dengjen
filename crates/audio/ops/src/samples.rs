use crate::{window, AudioOpsError};
use std::f32::consts::PI;
use std::ops::Range;

/// Fixed for all chunks, so loudness does not differ between sentences; louder samples clip.
const OUTPUT_GAIN: f32 = 1.25;

/// Mono or interleaved samples, nominally in `-1.0..=1.0`.
#[derive(Clone, Debug, Default)]
#[must_use]
pub struct AudioSamples(Vec<f32>);

fn finite_or_silence(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        0.0
    }
}

fn scale_frame(frame: &mut [f32], gain: f32) {
    frame
        .iter_mut()
        .for_each(|sample| *sample = finite_or_silence(*sample) * gain);
}

fn is_audible(sample: f32, threshold: f32) -> bool {
    sample.is_finite() && sample.abs() > threshold
}

/// Quarter sine rising from 0 at `position` 0 to 1 at `position == span`.
fn fade_gain(position: usize, span: f32) -> f32 {
    (position as f32 / span * PI / 2.0).sin()
}

fn apply_fade<'a>(frames: impl Iterator<Item = &'a mut [f32]>, length: usize, span: f32) {
    frames
        .take(length)
        .enumerate()
        .for_each(|(position, frame)| scale_frame(frame, fade_gain(position, span)));
}

fn overlap_gain(offset: usize, span: f32) -> f32 {
    if span == 0.0 {
        return 0.5;
    }
    offset as f32 / span
}

// NaN and infinities become silence.
fn to_pcm(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    (sample * OUTPUT_GAIN * f32::from(i16::MAX)).clamp(f32::from(i16::MIN), f32::from(i16::MAX))
        as i16
}

impl AudioSamples {
    pub fn new(samples: Vec<f32>) -> Self {
        Self(samples)
    }

    pub fn as_slice(&self) -> &[f32] {
        &self.0
    }

    pub fn as_vec(&self) -> &Vec<f32> {
        &self.0
    }

    pub fn as_mut_vec(&mut self) -> &mut Vec<f32> {
        &mut self.0
    }

    pub fn into_vec(self) -> Vec<f32> {
        self.0
    }

    pub fn take(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.0)
    }

    /// Removes and returns the part of `range` that lies inside the buffer.
    pub fn take_range(&mut self, range: Range<usize>) -> Vec<f32> {
        let range = self.clamp_range(range);
        self.0.drain(range).collect()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn to_i16_vec(&self) -> Vec<i16> {
        self.0.iter().map(|&sample| to_pcm(sample)).collect()
    }

    /// Little-endian 16-bit PCM without a header, converted as by [`Self::to_i16_vec`].
    pub fn as_wave_bytes(&self) -> Vec<u8> {
        self.0
            .iter()
            .flat_map(|&sample| to_pcm(sample).to_le_bytes())
            .collect()
    }

    pub fn merge(&mut self, mut other: Self) {
        self.0.append(&mut other.0);
    }

    /// Only peaks above `max_value` are scaled down to it. Non-finite samples become 0 and do not
    /// set the peak. A limit that is not above 0, NaN included, silences the buffer.
    pub fn normalize(&mut self, max_value: f32) {
        let peak = self
            .0
            .iter()
            .filter(|sample| sample.is_finite())
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        let audible = max_value > 0.0;
        let divisor = (peak / max_value).max(1.0);
        self.0.iter_mut().for_each(|sample| {
            *sample = if audible && sample.is_finite() {
                *sample / divisor
            } else {
                0.0
            };
        });
    }

    /// Multiplies the buffer by a Hann window. For mono audio; see
    /// [`Self::apply_hanning_window_frames`] for interleaved audio.
    pub fn apply_hanning_window(&mut self) -> Result<(), AudioOpsError> {
        self.apply_hanning_window_frames(1)
    }

    /// [`Self::apply_hanning_window`] for interleaved audio: the window spans the frames, and
    /// every channel of a frame has the same gain. Drops a trailing partial frame.
    pub fn apply_hanning_window_frames(
        &mut self,
        num_channels: usize,
    ) -> Result<(), AudioOpsError> {
        let channels = num_channels.max(1);
        self.drop_partial_frame(channels);
        if self.0.is_empty() {
            return Ok(());
        }
        let gains = window::hann(self.len() / channels)?;
        self.0
            .chunks_exact_mut(channels)
            .zip(gains)
            .for_each(|(frame, gain)| scale_frame(frame, gain));
        Ok(())
    }

    /// Linear crossfade of this tail into the head of `other`; a 1-sample overlap averages.
    /// Non-finite samples in the overlap count as silence. For mono audio; see
    /// [`Self::overlap_frames_with`] for interleaved audio.
    pub fn overlap_with(&mut self, other: &mut Self, overlap_len: usize) {
        let overlap = overlap_len.min(self.len()).min(other.len());
        self.blend_tail(&other.0, overlap, 1);
    }

    /// [`Self::overlap_with`] for interleaved audio: the overlap counts frames, and every channel
    /// of a frame has the same gain. Drops a trailing partial frame of `self` and ignores one of
    /// `other`.
    pub fn overlap_frames_with(
        &mut self,
        other: &Self,
        overlap_frames: usize,
        num_channels: usize,
    ) {
        let channels = num_channels.max(1);
        let other_len = other.len() - other.len() % channels;
        self.drop_partial_frame(channels);
        let overlap = overlap_frames
            .min(self.len() / channels)
            .min(other_len / channels);
        let head = other.0.get(..other_len).unwrap_or_default();
        self.blend_tail(head, overlap, channels);
    }

    fn blend_tail(&mut self, other: &[f32], frames: usize, channels: usize) {
        let overlap = frames * channels;
        let tail_start = self.len() - overlap;
        let span = frames.saturating_sub(1) as f32;
        self.0
            .iter_mut()
            .skip(tail_start)
            .zip(other)
            .enumerate()
            .for_each(|(offset, (mine, &theirs))| {
                let gain = overlap_gain(offset / channels, span);
                *mine = finite_or_silence(*mine) * (1.0 - gain) + finite_or_silence(theirs) * gain;
            });
        self.0.extend(other.iter().skip(overlap));
    }

    /// Fades in the first `fade_samples` samples. The gain rises from 0 at the start and stays
    /// below 1 within the faded span. For mono audio; see [`Self::fade_in_frames`] for
    /// interleaved audio.
    pub fn fade_in(&mut self, fade_samples: usize) {
        self.fade_in_frames(fade_samples, 1);
    }

    /// [`Self::fade_in`] for interleaved audio: the fade counts frames, and every channel of a
    /// frame has the same gain. Drops a trailing partial frame.
    pub fn fade_in_frames(&mut self, fade_frames: usize, num_channels: usize) {
        let channels = num_channels.max(1);
        self.drop_partial_frame(channels);
        let length = fade_frames.min(self.len() / channels);
        apply_fade(self.0.chunks_exact_mut(channels), length, length as f32);
    }

    /// Fades out the last `fade_samples` samples. The gain rises from 0 at the end and stays
    /// below 1 within the faded span. For mono audio; see [`Self::fade_out_frames`] for
    /// interleaved audio.
    pub fn fade_out(&mut self, fade_samples: usize) {
        self.fade_out_frames(fade_samples, 1);
    }

    /// [`Self::fade_out`] for interleaved audio: the fade counts frames, and every channel of a
    /// frame has the same gain. Drops a trailing partial frame.
    pub fn fade_out_frames(&mut self, fade_frames: usize, num_channels: usize) {
        let channels = num_channels.max(1);
        self.drop_partial_frame(channels);
        let length = fade_frames.min(self.len() / channels);
        let frames = self.0.chunks_exact_mut(channels).rev();
        apply_fade(frames, length, length as f32);
    }

    /// Fades both ends, each over at most half the buffer, reaching full gain. Does nothing when
    /// that length is below 2. For mono audio; see [`Self::crossfade_frames`] for interleaved
    /// audio.
    pub fn crossfade(&mut self, fade_samples: usize) {
        self.crossfade_frames(fade_samples, 1);
    }

    /// [`Self::crossfade`] for interleaved audio: the lengths count frames, and every channel of
    /// a frame has the same gain. Drops a trailing partial frame.
    pub fn crossfade_frames(&mut self, fade_frames: usize, num_channels: usize) {
        let channels = num_channels.max(1);
        self.drop_partial_frame(channels);
        let length = fade_frames.min(self.len() / channels / 2);
        if length < 2 {
            return;
        }
        let span = (length - 1) as f32;
        apply_fade(self.0.chunks_exact_mut(channels), length, span);
        apply_fade(self.0.chunks_exact_mut(channels).rev(), length, span);
    }

    /// Zeroes each sample in the range that is not finite or not below `cutoff`. Compares signed
    /// values, not magnitudes.
    pub fn zero_samples_above(&mut self, sample_range: Range<usize>, cutoff: f32) {
        self.zero_unless(sample_range, |sample| sample < cutoff);
    }

    /// Zeroes each sample in the range that is not finite or not above `cutoff`. Compares signed
    /// values, not magnitudes.
    pub fn zero_samples_below(&mut self, sample_range: Range<usize>, cutoff: f32) {
        self.zero_unless(sample_range, |sample| sample > cutoff);
    }

    /// Removes single samples, not whole frames, that are not finite or whose magnitude does not
    /// exceed the threshold. For mono audio; see [`Self::strip_silent_frames`] for interleaved
    /// audio.
    pub fn strip_silence(&mut self, sample_range: Range<usize>, silence_threshold: f32) {
        let range = self.clamp_range(sample_range);
        let kept: Vec<f32> = self
            .0
            .iter()
            .skip(range.start)
            .take(range.len())
            .copied()
            .filter(|&sample| is_audible(sample, silence_threshold))
            .collect();
        self.0.splice(range, kept);
    }

    /// Removes each frame of `frame_range` in which no finite sample's magnitude exceeds the
    /// threshold. Drops a trailing partial frame.
    pub fn strip_silent_frames(
        &mut self,
        frame_range: Range<usize>,
        silence_threshold: f32,
        num_channels: usize,
    ) {
        let channels = num_channels.max(1);
        self.drop_partial_frame(channels);
        if frame_range.is_empty() || frame_range.start >= self.len() / channels {
            return;
        }
        self.0 = self
            .0
            .chunks_exact(channels)
            .enumerate()
            .filter(|(index, frame)| {
                !frame_range.contains(index)
                    || frame
                        .iter()
                        .any(|&sample| is_audible(sample, silence_threshold))
            })
            .flat_map(|(_, frame)| frame.iter().copied())
            .collect();
    }

    /// Cuts after the last whole frame that holds a finite sample whose magnitude exceeds the
    /// threshold. Empties the buffer when no frame qualifies, and always drops a trailing partial
    /// frame.
    pub fn trim_trailing_silence(&mut self, threshold: f32, num_channels: usize) {
        let channels = num_channels.max(1);
        let kept_frames = self
            .0
            .chunks_exact(channels)
            .rposition(|frame| frame.iter().any(|&sample| is_audible(sample, threshold)))
            .map_or(0, |last| last + 1);
        self.0.truncate(kept_frames * channels);
    }

    pub fn to_decibel(&self) -> Vec<f32> {
        self.0
            .iter()
            .map(|sample| 20.0 * sample.abs().log10())
            .collect()
    }

    fn clamp_range(&self, range: Range<usize>) -> Range<usize> {
        let end = range.end.min(self.len());
        range.start.min(end)..end
    }

    fn zero_unless(&mut self, range: Range<usize>, keep: impl Fn(f32) -> bool) {
        let range = self.clamp_range(range);
        self.0
            .iter_mut()
            .skip(range.start)
            .take(range.len())
            .filter(|sample| !(sample.is_finite() && keep(**sample)))
            .for_each(|sample| *sample = 0.0);
    }

    fn drop_partial_frame(&mut self, channels: usize) {
        self.0.truncate(self.len() - self.len() % channels);
    }
}

impl From<AudioSamples> for Vec<f32> {
    fn from(samples: AudioSamples) -> Self {
        samples.into_vec()
    }
}

impl From<Vec<f32>> for AudioSamples {
    fn from(raw: Vec<f32>) -> Self {
        Self::new(raw)
    }
}

impl IntoIterator for AudioSamples {
    type Item = f32;
    type IntoIter = std::vec::IntoIter<f32>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
