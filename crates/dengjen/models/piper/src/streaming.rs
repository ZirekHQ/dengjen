//! The streaming model: an encoder that runs once and a decoder that runs per chunk of mel frames.

use crate::config::ModelConfig;
use crate::encoding::TokenIds;
use crate::inputs::{
    detect_input_slots, ensure_language_id_resolvable, first_output, inference_error, VitsInputSlot,
};
use crate::model_files::load_session;
use crate::synth_config::PiperSynthesisConfig;
use crate::voice::Voice;
use dengjen_tts_core::{
    lock_ignoring_poison, Audio, AudioInfo, AudioSamples, AudioStreamIterator, CancellationToken,
    DengjenAudioResult, DengjenError, DengjenModel, DengjenResult, Phonemes, SynthesisConfig,
    UnknownSymbol,
};
use ndarray::{Array1, ArrayD, ArrayView, ArrayViewD, Axis};
use ort::session::{Session, SessionInputValue, SessionOutputs};
use ort::value::{Tensor, TensorRef};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MIN_CHUNK_SIZE: isize = 44;
const MAX_CHUNK_SIZE: usize = 1024;
const DEFAULT_HOP_LENGTH: usize = 256;
/// Mel frames of context each chunk needs on both sides for its output to match a one-shot
/// decode of the whole utterance.
const MIN_DECODER_CONTEXT_FRAMES: usize = 20;

/// The padding actually used: a caller's `chunk_padding`, raised to the decoder's minimum context.
fn effective_chunk_padding(requested: usize) -> usize {
    requested.max(MIN_DECODER_CONTEXT_FRAMES)
}

/// Streaming (`encoder.onnx` + `decoder.onnx`) Piper / Piper-Plus VITS synthesis model.
///
/// Like [`crate::VitsModel`], `openjtalk` voices whose encoder graph declares `prosody_features`
/// emit tab-separated inline prosody trailers (`"{phonemes}\t{a1},{a2},{a3};..."`) from
/// [`DengjenModel::phonemize_text`] and also accept plain untagged phoneme strings during synthesis.
pub struct VitsStreamingModel {
    voice: Voice,
    encoder_input_slots: Vec<VitsInputSlot>,
    encoder_model: Mutex<Session>,
    decoder_model: Arc<Mutex<Session>>,
}

impl VitsStreamingModel {
    pub(crate) fn from_config(
        config: ModelConfig,
        config_path: &Path,
        encoder_path: &Path,
        decoder_path: &Path,
    ) -> DengjenResult<Self> {
        let encoder_model = load_session(encoder_path)?;
        let encoder_input_slots = detect_input_slots(&encoder_model, config.num_speakers)?;
        ensure_language_id_resolvable(&config, &encoder_input_slots)?;
        let decoder_model = load_session(decoder_path)?;
        let records_prosody = encoder_input_slots.contains(&VitsInputSlot::ProsodyFeatures);
        Ok(Self {
            voice: Voice::load(config, config_path, records_prosody)?,
            encoder_input_slots,
            encoder_model: Mutex::new(encoder_model),
            decoder_model: Arc::new(Mutex::new(decoder_model)),
        })
    }

    fn synthesize(&self, phonemes: &str, tokens: TokenIds) -> DengjenAudioResult {
        let started_at = Instant::now();
        let samples = self
            .run_encoder(phonemes, tokens)?
            .infer_decoder(&self.decoder_model)?;
        let inference_ms = started_at.elapsed().as_millis() as f32;
        Ok(Audio::new(
            samples,
            self.voice.sample_rate(),
            Some(inference_ms),
        ))
    }

    fn run_encoder(&self, phonemes: &str, tokens: TokenIds) -> DengjenResult<EncoderOutputs> {
        let inputs = self
            .voice
            .session_inputs(&self.encoder_input_slots, phonemes, tokens)?;
        let mut session = lock_ignoring_poison(&self.encoder_model);
        let outputs = session.run(inputs.as_slice()).map_err(inference_error)?;
        EncoderOutputs::from_values(&outputs)
    }
}

impl DengjenModel for VitsStreamingModel {
    /// Phonemizes `text` into per-sentence strings (appending `"\t{a1},{a2},{a3};..."` inline
    /// prosody trailers for `openjtalk` voices whose encoder graph declares `prosody_features`).
    #[tracing::instrument(skip(self, text), fields(text_len = text.len()), err)]
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        self.voice.phonemize(text)
    }

    fn unknown_phoneme(&self, phonemes: &str) -> DengjenResult<Option<UnknownSymbol>> {
        Ok(self
            .voice
            .unknown_phoneme(phonemes)
            .map(UnknownSymbol::Phoneme))
    }

    fn sound_set(&self) -> DengjenResult<Vec<String>> {
        Ok(self.voice.sound_set())
    }

    #[tracing::instrument(skip(self, phoneme_batches), fields(batch_len = phoneme_batches.len()), err)]
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        let tokens = self.voice.token_ids()?;
        phoneme_batches
            .iter()
            .map(|phonemes| self.synthesize(phonemes, tokens))
            .collect()
    }

    #[tracing::instrument(skip(self, phonemes), fields(phonemes_len = phonemes.len()), err)]
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.synthesize(&phonemes, self.voice.token_ids()?)
    }

    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some((&self.voice.factory_synthesis_config()).into()))
    }

    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some((&self.voice.synthesis_config()).into()))
    }

    fn set_fallback_synthesis_config(&self, config: &SynthesisConfig) -> DengjenResult<()> {
        self.voice
            .set_synthesis_config(&PiperSynthesisConfig::from(config))
    }

    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(Some(self.voice.language_code().to_string()))
    }

    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(self.voice.speakers()))
    }

    fn speaker_name_to_id(&self, name: &str) -> DengjenResult<Option<i64>> {
        Ok(self.voice.speaker_id(name))
    }

    fn properties(&self) -> DengjenResult<HashMap<String, String>> {
        Ok(self.voice.properties())
    }

    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(self.voice.audio_info())
    }

    fn supports_streaming_output(&self) -> bool {
        true
    }

    #[tracing::instrument(
        skip(self, phonemes, cancel_token),
        fields(phonemes_len = phonemes.len(), chunk_size),
        err
    )]
    fn stream_synthesis(
        &self,
        phonemes: String,
        chunk_size: usize,
        chunk_padding: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        // Skip the encoder pass entirely rather than erroring: a cancellation must stay silent.
        if cancel_token.is_cancelled() {
            return Ok(Box::new(std::iter::empty()));
        }
        let encoder_outputs = self.run_encoder(&phonemes, self.voice.token_ids()?)?;
        Ok(Box::new(SpeechStreamer::new(
            Arc::clone(&self.decoder_model),
            encoder_outputs,
            chunk_size,
            effective_chunk_padding(chunk_padding),
            self.voice.hop_length().unwrap_or(DEFAULT_HOP_LENGTH),
            cancel_token,
        )?))
    }
}

struct EncoderOutputs {
    z: ArrayD<f32>,
    y_mask: ArrayD<f32>,
    /// The speaker conditioning, empty for a voice without one.
    g: ArrayD<f32>,
}

fn required_output(values: &SessionOutputs, name: &str) -> DengjenResult<ArrayD<f32>> {
    optional_output(values, name)?
        .ok_or_else(|| DengjenError::InferenceError(format!("Encoder output `{name}` is missing")))
}

fn optional_output(values: &SessionOutputs, name: &str) -> DengjenResult<Option<ArrayD<f32>>> {
    let Some(value) = values.get(name) else {
        return Ok(None);
    };
    let (shape, data) = value.try_extract_tensor::<f32>().map_err(inference_error)?;
    ArrayD::from_shape_vec(shape.to_ixdyn(), data.to_vec())
        .map(Some)
        .map_err(inference_error)
}

fn require_frame_axis(name: &str, array: &ArrayD<f32>) -> DengjenResult<()> {
    if array.ndim() < 3 {
        return Err(DengjenError::with_message(format!(
            "Encoder output `{name}` must have at least 3 dimensions, got shape {:?}",
            array.shape()
        )));
    }
    Ok(())
}

/// Borrows a contiguous view and copies any other: ort rejects the views that slicing the frame
/// axis yields.
fn decoder_input(view: ArrayViewD<'_, f32>) -> DengjenResult<SessionInputValue<'_>> {
    if view.is_standard_layout() {
        return Ok(TensorRef::from_array_view(view)
            .map_err(inference_error)?
            .into());
    }
    Ok(Tensor::from_array(view.as_standard_layout().into_owned())
        .map_err(inference_error)?
        .into())
}

impl EncoderOutputs {
    /// # Errors
    ///
    /// Returns an error if `z` or `y_mask` is missing or has no frame axis, or if any output the
    /// decoder protocol names is not a float tensor.
    fn from_values(values: &SessionOutputs) -> DengjenResult<Self> {
        let z = required_output(values, "z")?;
        let y_mask = required_output(values, "y_mask")?;
        require_frame_axis("z", &z)?;
        require_frame_axis("y_mask", &y_mask)?;
        optional_output(values, "p_duration")?;
        let g = optional_output(values, "g")?
            .unwrap_or_else(|| Array1::<f32>::from_iter([]).into_dyn());
        Ok(Self { z, y_mask, g })
    }

    fn decoder_inputs<'a>(
        &'a self,
        z: ArrayViewD<'a, f32>,
        y_mask: ArrayViewD<'a, f32>,
    ) -> DengjenResult<Vec<SessionInputValue<'a>>> {
        let mut inputs = vec![decoder_input(z)?, decoder_input(y_mask)?];
        if !self.g.is_empty() {
            inputs.push(decoder_input(self.g.view())?);
        }
        Ok(inputs)
    }

    fn infer_decoder(&self, session: &Mutex<Session>) -> DengjenResult<AudioSamples> {
        let inputs = self.decoder_inputs(self.z.view(), self.y_mask.view())?;
        let mut session = lock_ignoring_poison(session);
        let outputs = session.run(inputs.as_slice()).map_err(inference_error)?;
        let first = first_output(&outputs)?;
        let (_, samples) = first.try_extract_tensor::<f32>().map_err(inference_error)?;
        Ok(samples.to_vec().into())
    }
}

struct SpeechStreamer {
    decoder_model: Arc<Mutex<Session>>,
    encoder_outputs: EncoderOutputs,
    mel_chunker: AdaptiveMelChunker,
    one_shot: bool,
    cancel_token: CancellationToken,
}

impl SpeechStreamer {
    fn new(
        decoder_model: Arc<Mutex<Session>>,
        encoder_outputs: EncoderOutputs,
        chunk_size: usize,
        chunk_padding: usize,
        hop_length: usize,
        cancel_token: CancellationToken,
    ) -> DengjenResult<Self> {
        let num_frames = *encoder_outputs.z.shape().get(2).ok_or_else(|| {
            DengjenError::with_message("Invalid encoder output: expected a time axis".to_string())
        })?;

        let mel_chunker = AdaptiveMelChunker::new(
            num_frames as isize,
            chunk_size as isize,
            chunk_padding as isize,
            hop_length as isize,
        );
        let one_shot = num_frames <= (mel_chunker.base_chunk_size * 2 + chunk_padding * 2);
        Ok(Self {
            mel_chunker,
            decoder_model,
            encoder_outputs,
            one_shot,
            cancel_token,
        })
    }

    fn synthesize_chunk(
        &self,
        mel_index: ndarray::Slice,
        audio_index: ndarray::Slice,
    ) -> DengjenResult<AudioSamples> {
        let z = self.encoder_outputs.z.view();
        let y_mask = self.encoder_outputs.y_mask.view();
        let inputs = self.encoder_outputs.decoder_inputs(
            z.slice_axis(Axis(2), mel_index),
            y_mask.slice_axis(Axis(2), mel_index),
        )?;

        let mut session = lock_ignoring_poison(&self.decoder_model);
        let outputs = session.run(inputs.as_slice()).map_err(inference_error)?;
        let first = first_output(&outputs)?;
        let (shape, data) = first.try_extract_tensor::<f32>().map_err(inference_error)?;
        let waveform = ArrayView::from_shape(shape.to_ixdyn(), data).map_err(|e| {
            DengjenError::with_message(format!("Invalid model audio output shape: {}", e))
        })?;
        trim_chunk_padding(waveform, audio_index)
    }
}

/// Cuts the decoder context off a chunk's audio and returns the samples unchanged.
///
/// No fade is applied: the kept regions of consecutive chunks tile the utterance exactly, and
/// with enough decoder context (see [`MIN_DECODER_CONTEXT_FRAMES`]) their edges already match
/// a one-shot decode. Fading each chunk to silence at both ends would put a dip at every seam.
fn trim_chunk_padding(
    waveform: ArrayViewD<f32>,
    audio_index: ndarray::Slice,
) -> DengjenResult<AudioSamples> {
    Ok(waveform
        .slice_axis(Axis(2), audio_index)
        .as_slice()
        .ok_or_else(|| DengjenError::with_message("Invalid model audio output"))?
        .to_vec()
        .into())
}

impl Iterator for SpeechStreamer {
    type Item = DengjenResult<AudioSamples>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.cancel_token.is_cancelled() {
            return None;
        }
        let (mel_index, audio_index) = self.mel_chunker.next()?;
        if self.one_shot {
            self.mel_chunker.consume();
            return Some(self.encoder_outputs.infer_decoder(&self.decoder_model));
        }
        Some(self.synthesize_chunk(mel_index, audio_index))
    }
}

struct AdaptiveMelChunker {
    num_frames: isize,
    base_chunk_size: usize,
    padding: isize,
    hop_length: isize,

    cursor: Option<isize>,
    chunks_emitted: usize,
}

impl AdaptiveMelChunker {
    /// `chunk_size` is raised to at least `chunk_padding`: every chunk after the first starts
    /// its mel slice `chunk_padding` frames before the previous chunk's kept region ends, so a
    /// first chunk narrower than the padding would need a slice that starts before frame 0.
    fn new(num_frames: isize, chunk_size: isize, chunk_padding: isize, hop_length: isize) -> Self {
        Self {
            num_frames,
            base_chunk_size: chunk_size.max(chunk_padding).max(0) as usize,
            padding: chunk_padding,
            hop_length,
            cursor: Some(0),
            chunks_emitted: 0,
        }
    }

    fn consume(&mut self) {
        self.cursor = None;
    }

    /// Grows with each chunk up to [`MAX_CHUNK_SIZE`], but never below the padding: like
    /// `chunk_size` in [`Self::new`], a first chunk narrower than the padding would need a
    /// second mel slice that starts before frame 0.
    fn current_chunk_width(&self) -> isize {
        let cap = MAX_CHUNK_SIZE.max(self.padding.max(0) as usize);
        self.base_chunk_size
            .max(1)
            .saturating_mul(self.chunks_emitted + 1)
            .min(cap) as isize
    }
}

impl Iterator for AdaptiveMelChunker {
    type Item = (ndarray::Slice, ndarray::Slice);

    fn next(&mut self) -> Option<Self::Item> {
        let region_start = self.cursor?;

        let (mel_start, lead_trim) = if region_start == 0 {
            (0, 0)
        } else {
            (region_start - self.padding * 2, self.padding)
        };

        let padded_end = region_start + self.current_chunk_width() + self.padding;

        let is_final = self.num_frames - padded_end <= MIN_CHUNK_SIZE;

        let (mel_end, tail_trim) = if is_final {
            (None, None)
        } else {
            (Some(padded_end), Some(-self.padding))
        };

        self.chunks_emitted += 1;
        self.cursor = mel_end;

        Some((
            ndarray::Slice::new(mel_start, mel_end, 1),
            ndarray::Slice::new(
                lead_trim * self.hop_length,
                tail_trim.map(|frames| frames * self.hop_length),
                1,
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ndarray::{Array, IxDyn};

    fn encoder_outputs(frames: usize) -> EncoderOutputs {
        let filled = |channels: usize| {
            Array::from_shape_vec(
                IxDyn(&[1, channels, frames]),
                (0..channels * frames).map(|i| i as f32).collect(),
            )
            .unwrap()
        };
        EncoderOutputs {
            z: filled(192),
            y_mask: filled(1),
            g: Array1::<f32>::from_iter([0.5, 0.25]).into_dyn(),
        }
    }

    #[test]
    fn decoder_inputs_accepts_mel_chunk_sliced_along_the_frame_axis() {
        let outputs = encoder_outputs(100);
        let slice = ndarray::Slice::new(10, Some(60), 1);
        let z = outputs.z.view();
        let y_mask = outputs.y_mask.view();

        let inputs = outputs.decoder_inputs(
            z.slice_axis(Axis(2), slice),
            y_mask.slice_axis(Axis(2), slice),
        );

        assert_eq!(inputs.unwrap().len(), 3);
    }

    #[test]
    fn adaptive_mel_chunker_scales_audio_index_by_default_hop_length() {
        let mut chunker = AdaptiveMelChunker::new(5000, 100, 10, 256);
        let _first = chunker.next().unwrap();
        let (_, audio_index) = chunker.next().unwrap();
        assert_eq!(audio_index.start, 10 * 256);
        assert_eq!(audio_index.end, Some(-10 * 256));
    }

    #[test]
    fn adaptive_mel_chunker_scales_audio_index_by_custom_hop_length() {
        let mut chunker = AdaptiveMelChunker::new(5000, 100, 10, 100);
        let _first = chunker.next().unwrap();
        let (_, audio_index) = chunker.next().unwrap();
        assert_eq!(audio_index.start, 10 * 100);
        assert_eq!(audio_index.end, Some(-10 * 100));
    }

    #[test]
    fn adaptive_mel_chunker_clamps_chunk_width_at_max() {
        let mut chunker = AdaptiveMelChunker::new(100_000, 600, 10, 256);

        let (first_mel, _) = chunker.next().unwrap();
        assert_eq!(first_mel.end, Some(610));

        let (second_mel, _) = chunker.next().unwrap();

        assert_eq!(second_mel.end, Some(610 + MAX_CHUNK_SIZE as isize + 10));
        assert_eq!(chunker.current_chunk_width(), MAX_CHUNK_SIZE as isize);
    }

    #[test]
    fn adaptive_mel_chunker_terminates_when_remaining_frames_fall_below_minimum() {
        let mut chunker = AdaptiveMelChunker::new(50, 10, 5, 10);
        let (mel_index, audio_index) = chunker.next().unwrap();
        assert_eq!(mel_index.end, None);
        assert_eq!(audio_index.end, None);
        assert!(chunker.next().is_none());
    }

    #[test]
    fn effective_chunk_padding_raises_small_padding_to_the_decoder_context() {
        assert_eq!(effective_chunk_padding(0), MIN_DECODER_CONTEXT_FRAMES);
        assert_eq!(effective_chunk_padding(3), MIN_DECODER_CONTEXT_FRAMES);
        assert_eq!(effective_chunk_padding(32), 32);
    }

    #[test]
    fn adaptive_mel_chunker_kept_audio_tiles_the_utterance_without_gaps_or_overlap() {
        for (num_frames, chunk_size, padding) in [
            (766, 55, 20),
            (5000, 55, 20),
            (300, 72, 3),
            (2000, 100, 32),
            (300, 10, 20),
            (766, 1, 20),
            (200, 0, 20),
            (10_000, 10, 2000),
            (5000, 55, 1500),
        ] {
            let hop = 256;
            let mut next_expected = 0;
            for (mel, audio) in AdaptiveMelChunker::new(num_frames, chunk_size, padding, hop) {
                assert!(
                    mel.start >= 0,
                    "mel slice starts before frame 0 \
                     (num_frames {num_frames}, chunk {chunk_size}, padding {padding})"
                );
                let mel_end = mel.end.unwrap_or(num_frames);
                let kept_start = mel.start + audio.start / hop;
                let kept_end = mel_end + audio.end.map_or(0, |end| end / hop);
                assert_eq!(
                    kept_start, next_expected,
                    "gap or overlap at frame {next_expected} \
                     (num_frames {num_frames}, chunk {chunk_size}, padding {padding})"
                );
                assert!(kept_end > kept_start);
                next_expected = kept_end;
            }
            assert_eq!(next_expected, num_frames);
        }
    }

    #[test]
    fn trim_chunk_padding_keeps_the_edge_samples_at_full_amplitude() {
        let waveform = Array::from_elem(IxDyn(&[1, 1, 4096]), 0.5_f32);
        let trimmed =
            trim_chunk_padding(waveform.view(), ndarray::Slice::new(256, Some(-256), 1)).unwrap();
        assert_eq!(trimmed.len(), 4096 - 512);
        assert!(trimmed.as_slice().iter().all(|&s| s == 0.5));
    }

    #[test]
    fn adaptive_mel_chunker_terminates_when_chunk_size_and_padding_are_both_zero() {
        let chunker = AdaptiveMelChunker::new(1000, 0, 0, 10);
        let chunks: Vec<_> = chunker.take(1000).collect();
        assert!(
            chunks.len() < 1000,
            "iterator did not terminate within 1000 chunks"
        );
        assert_eq!(chunks.last().unwrap().0.end, None);
    }
}
