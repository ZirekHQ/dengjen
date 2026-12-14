use crate::config::{
    load_model_config, require_language_id, resolve_default_language_id,
    resolve_default_speaker_id, ModelConfig, PhonemeType,
};
use crate::phonemize::{split_inline_prosody, PhonemeEngines};
use crate::synth_config::PiperSynthesisConfig;
use crate::VitsModelCommons;
use dengjen_tts_core::{
    lock_ignoring_poison, read_ignoring_poison, Audio, AudioInfo, DengjenAudioResult, DengjenError,
    DengjenModel, DengjenResult, Phonemes, SynthesisConfig,
};
use ndarray::{Array1, Array2, Array3};
use ort::session::{RunOptions, Session, SessionInputValue};
use ort::value::{Tensor, TensorElementType, ValueType};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub(crate) fn reversed_mapping<K, V>(input: &HashMap<K, V>) -> HashMap<V, K>
where
    K: ToOwned<Owned = K>,
    V: ToOwned<Owned = V> + std::hash::Hash + std::cmp::Eq,
{
    input
        .iter()
        .map(|(key, value)| (value.to_owned(), key.to_owned()))
        .collect()
}

pub(crate) fn create_inference_session(model_path: &Path) -> Result<Session, ort::Error> {
    dengjen_tts_core::session_builder()?.commit_from_file(model_path)
}

pub(crate) fn session_init_error(cause: ort::Error) -> DengjenError {
    DengjenError::InferenceError(format!(
        "Failed to initialize onnxruntime inference session: `{}`",
        cause
    ))
}

pub(crate) fn inference_error(cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::InferenceError(format!("Failed to run model inference. Error: {}", cause))
}

pub(crate) fn first_output<'a>(
    outputs: &'a ort::session::SessionOutputs<'_>,
) -> DengjenResult<ort::value::ValueRef<'a>> {
    outputs
        .values()
        .next()
        .ok_or_else(|| inference_error("model returned no outputs"))
}

pub(crate) const DEFAULT_SPEAKER_EMBEDDING_DIM: usize = 256;
pub(crate) const MAX_SPEAKER_EMBEDDING_DIM: usize = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VitsInputSlot {
    PhonemeIds,
    InputLengths,
    Scales,
    SpeakerId,
    LanguageId,
    ProsodyFeatures,
    SpeakerEmbedding(usize),
    SpeakerEmbeddingMask,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RawGraphInput<'a> {
    pub(crate) name: &'a str,
    pub(crate) elem_type: Option<TensorElementType>,
    pub(crate) shape: Option<&'a [i64]>,
}

pub(crate) struct VitsInferenceParams<'a> {
    pub(crate) phoneme_ids: Vec<i64>,
    pub(crate) scales: [f32; 3],
    pub(crate) speaker: Option<i64>,
    pub(crate) default_speaker_id: i64,
    pub(crate) default_language_id: i64,
    pub(crate) prosody_features: Option<&'a [[i64; 3]]>,
}

fn parse_speaker_embedding_dim(shape: Option<&[i64]>) -> DengjenResult<usize> {
    match shape.and_then(|dims| dims.get(1).copied()) {
        None => Ok(DEFAULT_SPEAKER_EMBEDDING_DIM),
        Some(dim) if dim < 0 => Ok(DEFAULT_SPEAKER_EMBEDDING_DIM),
        Some(dim) => usize::try_from(dim)
            .ok()
            .filter(|d| (1..=MAX_SPEAKER_EMBEDDING_DIM).contains(d))
            .ok_or_else(|| {
                DengjenError::InvalidConfiguration(format!(
                    "Unsupported speaker_embedding dimension `{dim}` (must be in 1..={MAX_SPEAKER_EMBEDDING_DIM})"
                ))
            }),
    }
}

fn is_known_named_input(name: &str) -> bool {
    matches!(
        name,
        "input"
            | "input_lengths"
            | "scales"
            | "sid"
            | "lid"
            | "prosody_features"
            | "speaker_embedding"
            | "speaker_embeddings"
            | "speaker_embedding_mask"
    )
}

fn is_piper_plus_only_input(name: &str) -> bool {
    matches!(
        name,
        "lid"
            | "prosody_features"
            | "speaker_embedding"
            | "speaker_embeddings"
            | "speaker_embedding_mask"
    )
}

fn count_matching_slots(slots: &[VitsInputSlot], pred: fn(VitsInputSlot) -> bool) -> usize {
    slots.iter().copied().filter(|&s| pred(s)).count()
}

fn require_single_slot(
    slots: &[VitsInputSlot],
    label: &str,
    pred: fn(VitsInputSlot) -> bool,
) -> DengjenResult<()> {
    let n = count_matching_slots(slots, pred);
    (n == 1).then_some(()).ok_or_else(|| {
        DengjenError::InvalidConfiguration(format!(
            "VITS ONNX graph must declare `{label}` exactly once, found {n}"
        ))
    })
}

fn reject_duplicate_slot(
    slots: &[VitsInputSlot],
    label: &str,
    pred: fn(VitsInputSlot) -> bool,
) -> DengjenResult<()> {
    (count_matching_slots(slots, pred) <= 1)
        .then_some(())
        .ok_or_else(|| {
            DengjenError::InvalidConfiguration(format!(
                "VITS ONNX graph declares duplicate optional input `{label}`"
            ))
        })
}

fn validate_slot_cardinality(slots: &[VitsInputSlot]) -> DengjenResult<()> {
    require_single_slot(slots, "input", |s| s == VitsInputSlot::PhonemeIds)?;
    require_single_slot(slots, "input_lengths", |s| s == VitsInputSlot::InputLengths)?;
    require_single_slot(slots, "scales", |s| s == VitsInputSlot::Scales)?;
    reject_duplicate_slot(slots, "sid", |s| s == VitsInputSlot::SpeakerId)?;
    reject_duplicate_slot(slots, "lid", |s| s == VitsInputSlot::LanguageId)?;
    reject_duplicate_slot(slots, "prosody_features", |s| {
        s == VitsInputSlot::ProsodyFeatures
    })?;
    reject_duplicate_slot(slots, "speaker_embedding", |s| {
        matches!(s, VitsInputSlot::SpeakerEmbedding(_))
    })?;
    reject_duplicate_slot(slots, "speaker_embedding_mask", |s| {
        s == VitsInputSlot::SpeakerEmbeddingMask
    })
}

fn validate_prosody_slot(input: RawGraphInput<'_>) -> DengjenResult<VitsInputSlot> {
    let (Some(ty), Some(dims)) = (input.elem_type, input.shape) else {
        return Err(DengjenError::InvalidConfiguration(
            "`prosody_features` input must be a tensor of shape int64[1, T, 3]".to_string(),
        ));
    };
    if ty != TensorElementType::Int64 {
        return Err(DengjenError::InvalidConfiguration(
            "`prosody_features` input must have element type int64".to_string(),
        ));
    }
    let batch_ok = dims.first().copied().is_some_and(accepts_one);
    let time_ok = dims.get(1).copied().is_some_and(|t| t != 0);
    let width_ok = dims.get(2).copied() == Some(3);
    if dims.len() != 3 || !batch_ok || !time_ok || !width_ok {
        return Err(DengjenError::InvalidConfiguration(format!(
            "`prosody_features` input must have shape [1, T, 3], found {dims:?}"
        )));
    }
    Ok(VitsInputSlot::ProsodyFeatures)
}

fn validate_speaker_embedding_slot(input: RawGraphInput<'_>) -> DengjenResult<VitsInputSlot> {
    let (Some(TensorElementType::Float32), Some(dims)) = (input.elem_type, input.shape) else {
        return Err(DengjenError::InvalidConfiguration(format!(
            "`{}` input must be a float32 tensor",
            input.name
        )));
    };
    let batch_ok = dims.first().copied().is_some_and(accepts_one);
    if dims.len() != 2 || !batch_ok {
        return Err(DengjenError::InvalidConfiguration(format!(
            "`{}` input must have rank-2 shape [1, D], found {dims:?}",
            input.name
        )));
    }
    Ok(VitsInputSlot::SpeakerEmbedding(
        parse_speaker_embedding_dim(input.shape)?,
    ))
}

fn require_core_signature(
    idx: usize,
    input: RawGraphInput<'_>,
    slot: VitsInputSlot,
    signature: &str,
) -> DengjenResult<VitsInputSlot> {
    slot_matches_legacy_type(idx, input)
        .then_some(slot)
        .ok_or_else(|| {
            DengjenError::InvalidConfiguration(format!(
                "`{}` input must be a tensor of type {signature}",
                input.name
            ))
        })
}

fn map_named_slot(input: RawGraphInput<'_>) -> DengjenResult<VitsInputSlot> {
    match input.name {
        "input" => require_core_signature(0, input, VitsInputSlot::PhonemeIds, "int64[B, T]"),
        "input_lengths" => {
            require_core_signature(1, input, VitsInputSlot::InputLengths, "int64[B]")
        }
        "scales" => require_core_signature(2, input, VitsInputSlot::Scales, "float32[3]"),
        "sid" => require_core_signature(3, input, VitsInputSlot::SpeakerId, "int64[B]"),
        "lid" => require_core_signature(3, input, VitsInputSlot::LanguageId, "int64[B]"),
        "prosody_features" => validate_prosody_slot(input),
        "speaker_embedding" | "speaker_embeddings" => validate_speaker_embedding_slot(input),
        "speaker_embedding_mask" => validate_speaker_mask_slot(input),
        name => Err(DengjenError::InvalidConfiguration(format!(
            "Unsupported VITS ONNX input `{name}`"
        ))),
    }
}

fn slot_matches_legacy_type(idx: usize, input: RawGraphInput<'_>) -> bool {
    let (Some(ty), Some(dims)) = (input.elem_type, input.shape) else {
        return false;
    };
    match idx {
        0 => {
            ty == TensorElementType::Int64
                && matches!(dims, [batch, time] if accepts_one(*batch) && *time != 0)
        }
        1 | 3 => ty == TensorElementType::Int64 && matches!(dims, [batch] if accepts_one(*batch)),
        2 => ty == TensorElementType::Float32 && matches!(dims, [n] if *n < 0 || *n == 3),
        _ => false,
    }
}

/// Whether a graph dimension is symbolic (negative) or fixed at one.
fn accepts_one(dim: i64) -> bool {
    dim < 0 || dim == 1
}

fn validate_speaker_mask_slot(input: RawGraphInput<'_>) -> DengjenResult<VitsInputSlot> {
    let is_int64 = input.elem_type == Some(TensorElementType::Int64);
    let fits =
        matches!(input.shape, Some([batch, width]) if accepts_one(*batch) && accepts_one(*width));
    (is_int64 && fits)
        .then_some(VitsInputSlot::SpeakerEmbeddingMask)
        .ok_or_else(|| {
            DengjenError::InvalidConfiguration(format!(
                "`{}` input must be a tensor of type int64[1, 1]",
                input.name
            ))
        })
}

fn warn_if_embedding_has_no_mask(slots: &[VitsInputSlot]) {
    let has_embedding = slots
        .iter()
        .any(|s| matches!(s, VitsInputSlot::SpeakerEmbedding(_)));
    if has_embedding && !slots.contains(&VitsInputSlot::SpeakerEmbeddingMask) {
        tracing::warn!(
            "VITS ONNX graph takes a speaker embedding without a mask; a zero embedding is used"
        );
    }
}

fn has_misplaced_canonical_name(idx: usize, name: &str) -> bool {
    (name == "input" && idx != 0)
        || (name == "input_lengths" && idx != 1)
        || (name == "scales" && idx != 2)
        || (name == "sid" && idx != 3)
}

fn has_ambiguous_legacy_signature(raw_inputs: &[RawGraphInput<'_>]) -> bool {
    if raw_inputs
        .iter()
        .any(|inp| is_piper_plus_only_input(inp.name))
    {
        return true;
    }
    let any_misplaced = raw_inputs
        .iter()
        .enumerate()
        .any(|(idx, inp)| has_misplaced_canonical_name(idx, inp.name));
    any_misplaced
        && !raw_inputs
            .iter()
            .enumerate()
            .all(|(idx, &inp)| slot_matches_legacy_type(idx, inp))
}

fn default_positional_slots(with_speaker: bool) -> Vec<VitsInputSlot> {
    let mut slots = vec![
        VitsInputSlot::PhonemeIds,
        VitsInputSlot::InputLengths,
        VitsInputSlot::Scales,
    ];
    if with_speaker {
        slots.push(VitsInputSlot::SpeakerId);
    }
    slots
}

fn ensure_speaker_slot_for_multi_speaker(
    slots: &[VitsInputSlot],
    num_speakers: u32,
) -> DengjenResult<()> {
    if num_speakers > 1 && !slots.contains(&VitsInputSlot::SpeakerId) {
        return Err(DengjenError::InvalidConfiguration(format!(
            "Multi-speaker voice config (`num_speakers = {num_speakers}`) requires a `sid` speaker input in the VITS ONNX graph"
        )));
    }
    Ok(())
}

fn require_positional_speaker(raw_inputs: &[RawGraphInput<'_>]) -> DengjenResult<()> {
    if let Some(&input) = raw_inputs.get(3).filter(|i| i.elem_type.is_some()) {
        require_core_signature(3, input, VitsInputSlot::SpeakerId, "int64[B]")?;
    }
    Ok(())
}

fn parse_legacy_positional_slots(
    raw_inputs: &[RawGraphInput<'_>],
    num_speakers: u32,
) -> DengjenResult<Vec<VitsInputSlot>> {
    if has_ambiguous_legacy_signature(raw_inputs) {
        return Err(DengjenError::InvalidConfiguration(
            "Ambiguous VITS ONNX input signature mixing custom and canonical input names"
                .to_string(),
        ));
    }
    match raw_inputs.len() {
        3 if num_speakers <= 1 => Ok(default_positional_slots(false)),
        4 if num_speakers > 1 => {
            require_positional_speaker(raw_inputs)?;
            Ok(default_positional_slots(true))
        }
        3 => Err(DengjenError::InvalidConfiguration(format!(
            "Multi-speaker voice config (`num_speakers = {num_speakers}`) requires a 4-input VITS ONNX graph with a speaker input"
        ))),
        len => Err(DengjenError::InvalidConfiguration(format!(
            "Unsupported legacy VITS ONNX input signature of length {len}"
        ))),
    }
}

pub(crate) fn parse_input_slots(
    raw_inputs: &[RawGraphInput<'_>],
    num_speakers: u32,
) -> DengjenResult<Vec<VitsInputSlot>> {
    if raw_inputs.is_empty() {
        return Err(DengjenError::InvalidConfiguration(
            "VITS ONNX graph reports no inputs".to_string(),
        ));
    }
    if raw_inputs.iter().all(|inp| is_known_named_input(inp.name)) {
        let slots: Vec<VitsInputSlot> = raw_inputs
            .iter()
            .copied()
            .map(map_named_slot)
            .collect::<DengjenResult<_>>()?;
        validate_slot_cardinality(&slots)?;
        ensure_speaker_slot_for_multi_speaker(&slots, num_speakers)?;
        warn_if_embedding_has_no_mask(&slots);
        return Ok(slots);
    }
    parse_legacy_positional_slots(raw_inputs, num_speakers)
}

pub(crate) fn detect_input_slots(
    session: &Session,
    num_speakers: u32,
) -> DengjenResult<Vec<VitsInputSlot>> {
    let raw: Vec<RawGraphInput<'_>> = session
        .inputs()
        .iter()
        .map(|outlet| {
            let (elem_type, shape) = match outlet.dtype() {
                ValueType::Tensor { ty, shape, .. } => (Some(*ty), Some(&**shape)),
                _ => (None, None),
            };
            RawGraphInput {
                name: outlet.name(),
                elem_type,
                shape,
            }
        })
        .collect();
    parse_input_slots(&raw, num_speakers)
}

pub(crate) fn ensure_language_id_resolvable(
    config: &ModelConfig,
    slots: &[VitsInputSlot],
) -> DengjenResult<()> {
    if slots.contains(&VitsInputSlot::LanguageId) {
        require_language_id(config)?;
    }
    Ok(())
}

fn scalar_i64_input(value: i64) -> DengjenResult<SessionInputValue<'static>> {
    Ok(Tensor::from_array(Array1::<i64>::from_iter([value]))
        .map_err(inference_error)?
        .into())
}

fn build_prosody_input(
    phoneme_count: usize,
    rows: Option<&[[i64; 3]]>,
) -> DengjenResult<SessionInputValue<'static>> {
    let flat: Vec<i64> = match rows {
        None => vec![0_i64; phoneme_count.saturating_mul(3)],
        Some(matched) if matched.len() == phoneme_count => {
            matched.iter().flat_map(|row| row.iter().copied()).collect()
        }
        Some(mismatched) => {
            return Err(DengjenError::PhonemizationError(format!(
                "OpenJTalk prosody row count ({}) does not match phoneme ID count ({phoneme_count})",
                mismatched.len()
            )));
        }
    };
    let tensor =
        Array3::<i64>::from_shape_vec((1, phoneme_count, 3), flat).map_err(inference_error)?;
    Ok(Tensor::from_array(tensor).map_err(inference_error)?.into())
}

fn build_speaker_embedding_input(dim: usize) -> DengjenResult<SessionInputValue<'static>> {
    if dim == 0 || dim > MAX_SPEAKER_EMBEDDING_DIM {
        return Err(DengjenError::InvalidConfiguration(format!(
            "Unsupported speaker_embedding dimension `{dim}` (must be in 1..={MAX_SPEAKER_EMBEDDING_DIM})"
        )));
    }
    let emb = Array2::<f32>::zeros((1, dim));
    Ok(Tensor::from_array(emb).map_err(inference_error)?.into())
}

fn build_slot_value(
    slot: VitsInputSlot,
    phoneme_count: usize,
    params: &mut VitsInferenceParams<'_>,
) -> DengjenResult<SessionInputValue<'static>> {
    match slot {
        VitsInputSlot::PhonemeIds => {
            let raw_ids = std::mem::take(&mut params.phoneme_ids);
            let ids = Array2::<i64>::from_shape_vec((1, raw_ids.len()), raw_ids)
                .map_err(inference_error)?;
            Ok(Tensor::from_array(ids).map_err(inference_error)?.into())
        }
        VitsInputSlot::InputLengths => scalar_i64_input(phoneme_count as i64),
        VitsInputSlot::Scales => Ok(Tensor::from_array(Array1::<f32>::from_iter(params.scales))
            .map_err(inference_error)?
            .into()),
        VitsInputSlot::SpeakerId => {
            scalar_i64_input(params.speaker.unwrap_or(params.default_speaker_id))
        }
        VitsInputSlot::LanguageId => scalar_i64_input(params.default_language_id),
        VitsInputSlot::ProsodyFeatures => {
            build_prosody_input(phoneme_count, params.prosody_features)
        }
        VitsInputSlot::SpeakerEmbedding(dim) => build_speaker_embedding_input(dim),
        VitsInputSlot::SpeakerEmbeddingMask => Ok(Tensor::from_array(Array2::<i64>::zeros((1, 1)))
            .map_err(inference_error)?
            .into()),
    }
}

pub(crate) fn build_vits_inputs_for_slots(
    slots: &[VitsInputSlot],
    mut params: VitsInferenceParams<'_>,
) -> DengjenResult<Vec<SessionInputValue<'static>>> {
    let phoneme_count = params.phoneme_ids.len();
    slots
        .iter()
        .map(|&slot| build_slot_value(slot, phoneme_count, &mut params))
        .collect()
}

#[cfg(test)]
pub(crate) fn build_vits_inputs(
    phoneme_ids: Vec<i64>,
    scales: [f32; 3],
    speaker: Option<i64>,
) -> DengjenResult<Vec<SessionInputValue<'static>>> {
    let mut slots = vec![
        VitsInputSlot::PhonemeIds,
        VitsInputSlot::InputLengths,
        VitsInputSlot::Scales,
    ];
    if speaker.is_some() {
        slots.push(VitsInputSlot::SpeakerId);
    }
    build_vits_inputs_for_slots(
        &slots,
        VitsInferenceParams {
            phoneme_ids,
            scales,
            speaker,
            default_speaker_id: 0,
            default_language_id: 0,
            prosody_features: None,
        },
    )
}

pub(crate) fn snapshot_scales_and_speaker(
    synth_config: &RwLock<PiperSynthesisConfig>,
    num_speakers: u32,
    has_speaker_slot: bool,
    default_speaker_id: i64,
) -> ([f32; 3], Option<i64>) {
    let synth_config = read_ignoring_poison(synth_config);
    let scales = [
        synth_config.noise_scale,
        synth_config.length_scale,
        synth_config.noise_w,
    ];
    let speaker = (num_speakers > 1 || has_speaker_slot)
        .then(|| synth_config.speaker.unwrap_or(default_speaker_id));
    (scales, speaker)
}

/// Assembles the ONNX Runtime input tensor list shared by one-shot [`VitsModel`] and streaming
/// [`crate::VitsStreamingModel`] encoder runs so scale snapshotting, speaker resolution, language
/// selection, and OpenJTalk inline prosody extraction cannot diverge between the two modes.
pub(crate) fn prepare_vits_session_inputs(
    config: &ModelConfig,
    synth_config: &RwLock<PiperSynthesisConfig>,
    input_slots: &[VitsInputSlot],
    phonemes: &str,
    input_phonemes: Vec<i64>,
) -> DengjenResult<Vec<SessionInputValue<'static>>> {
    let default_speaker_id = resolve_default_speaker_id(config);
    let has_speaker_slot = input_slots.contains(&VitsInputSlot::SpeakerId);
    let (scales, speaker) = snapshot_scales_and_speaker(
        synth_config,
        config.num_speakers,
        has_speaker_slot,
        default_speaker_id,
    );
    let inline_prosody = if matches!(
        config.effective_phoneme_type(),
        PhonemeType::Openjtalk | PhonemeType::Multilingual
    ) && input_slots.contains(&VitsInputSlot::ProsodyFeatures)
    {
        split_inline_prosody(phonemes).1?
    } else {
        None
    };
    build_vits_inputs_for_slots(
        input_slots,
        VitsInferenceParams {
            phoneme_ids: input_phonemes,
            scales,
            speaker,
            default_speaker_id,
            default_language_id: resolve_default_language_id(config),
            prosody_features: inline_prosody.as_deref(),
        },
    )
}

/// Non-streaming Piper / Piper-Plus VITS synthesis model.
///
/// For `openjtalk` and `multilingual` voices whose ONNX graph declares a `prosody_features` input,
/// sentences returned by [`DengjenModel::phonemize_text`] carry an inline tab-separated prosody
/// trailer (`"{phonemes}\t{a1},{a2},{a3};..."`, one triple per phoneme token) so per-occurrence
/// prosody travels with each sentence across batch and parallel synthesis; `speak_one_sentence` and
/// `speak_batch` also accept plain untagged phoneme strings (defaulting prosody to zero).
pub struct VitsModel {
    synth_config: RwLock<PiperSynthesisConfig>,
    config: ModelConfig,
    speaker_map: HashMap<i64, String>,
    input_slots: Vec<VitsInputSlot>,
    session: Mutex<Session>,
    /// The options of the inference running now, so [`DengjenModel::interrupt`] can stop it
    /// from another thread.
    running: Mutex<Option<Arc<RunOptions>>>,
    engines: PhonemeEngines,
}

impl VitsModel {
    pub fn new(config_path: PathBuf, onnx_path: &Path) -> DengjenResult<Self> {
        let (config, synth_config) = load_model_config(&config_path)?;
        Self::from_config(config, synth_config, &config_path, onnx_path)
    }
    pub(crate) fn from_config(
        config: ModelConfig,
        synth_config: PiperSynthesisConfig,
        config_path: &Path,
        onnx_path: &Path,
    ) -> DengjenResult<Self> {
        let session = create_inference_session(onnx_path).map_err(session_init_error)?;
        let input_slots = detect_input_slots(&session, config.num_speakers)?;
        ensure_language_id_resolvable(&config, &input_slots)?;
        let records_prosody = input_slots.contains(&VitsInputSlot::ProsodyFeatures);
        let speaker_map = reversed_mapping(&config.speaker_id_map);
        let engines = PhonemeEngines::load(&config, config_path, records_prosody)?;
        Ok(Self {
            synth_config: RwLock::new(synth_config),
            config,
            speaker_map,
            input_slots,
            session: Mutex::new(session),
            running: Mutex::new(None),
            engines,
        })
    }
    /// Runs the model on `input_phonemes` and returns the samples, with run options that
    /// [`DengjenModel::interrupt`] can terminate while the run is in progress.
    fn infer_with_values(&self, phonemes: &str, input_phonemes: Vec<i64>) -> DengjenAudioResult {
        let inputs = prepare_vits_session_inputs(
            &self.config,
            &self.synth_config,
            &self.input_slots,
            phonemes,
            input_phonemes,
        )?;

        let options = Arc::new(RunOptions::new().map_err(inference_error)?);
        let mut session = lock_ignoring_poison(&self.session);
        *lock_ignoring_poison(&self.running) = Some(Arc::clone(&options));
        let started_at = std::time::Instant::now();
        let result = session.run_with_options(inputs.as_slice(), &*options);
        *lock_ignoring_poison(&self.running) = None;
        let outputs = result.map_err(inference_error)?;
        let inference_ms = started_at.elapsed().as_millis() as f32;

        let first = first_output(&outputs)?;
        let (_, samples) = first.try_extract_tensor::<f32>().map_err(inference_error)?;
        Ok(Audio::new(
            samples.to_vec().into(),
            self.config.audio.sample_rate as usize,
            Some(inference_ms),
        ))
    }
}

impl VitsModelCommons for VitsModel {
    fn get_synth_config(&self) -> &RwLock<PiperSynthesisConfig> {
        &self.synth_config
    }
    fn get_config(&self) -> &ModelConfig {
        &self.config
    }
    fn get_speaker_map(&self) -> &HashMap<i64, String> {
        &self.speaker_map
    }
    fn get_engines(&self) -> &PhonemeEngines {
        &self.engines
    }
}

impl DengjenModel for VitsModel {
    /// Phonemizes `text` into per-sentence strings.
    ///
    /// For `openjtalk` voices whose ONNX graph declares `prosody_features`, each returned sentence
    /// appends a tab-separated `[a1, a2, a3]` prosody trailer (`"{phonemes}\t{a1},{a2},{a3};..."`);
    /// voices without `prosody_features` emit plain phoneme strings.
    #[tracing::instrument(skip(self, text), fields(text_len = text.len()), err)]
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        self.do_phonemize_text(text)
    }

    #[tracing::instrument(skip(self, phoneme_batches), fields(batch_len = phoneme_batches.len()), err)]
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        let (pad_id, bos_id, eos_id) = self.get_meta_ids()?;
        phoneme_batches
            .into_iter()
            .map(|phonemes| {
                let ids = self.phonemes_to_input_ids(&phonemes, pad_id, bos_id, eos_id);
                self.infer_with_values(&phonemes, ids)
            })
            .collect()
    }

    #[tracing::instrument(skip(self, phonemes), fields(phonemes_len = phonemes.len()), err)]
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        let (pad_id, bos_id, eos_id) = self.get_meta_ids()?;
        let ids = self.phonemes_to_input_ids(&phonemes, pad_id, bos_id, eos_id);
        self.infer_with_values(&phonemes, ids)
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(SynthesisConfig::from(
            &self.factory_synthesis_config(),
        )))
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(SynthesisConfig::from(
            &read_ignoring_poison(&self.synth_config).clone(),
        )))
    }
    fn set_fallback_synthesis_config(
        &self,
        synthesis_config: &SynthesisConfig,
    ) -> DengjenResult<()> {
        self._do_set_default_synth_config(&PiperSynthesisConfig::from(synthesis_config))
    }
    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(self.language())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(self.get_speaker_map()))
    }
    fn speaker_name_to_id(&self, name: &str) -> DengjenResult<Option<i64>> {
        Ok(self.config.speaker_id_map.get(name).copied())
    }
    fn properties(&self) -> DengjenResult<HashMap<String, String>> {
        Ok(self.get_properties())
    }
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        self.get_audio_output_info()
    }
    /// Terminates the run in progress, if any; the next run gets fresh options so it is unaffected.
    fn interrupt(&self) -> bool {
        lock_ignoring_poison(&self.running)
            .as_ref()
            .is_some_and(|options| options.terminate().is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_vits_inputs_adds_a_speaker_tensor_only_when_a_speaker_is_given() {
        let scales = [0.667, 1.0, 0.8];
        let single = build_vits_inputs(vec![1, 2, 3], scales, None).unwrap();
        let multi = build_vits_inputs(vec![1, 2, 3], scales, Some(2)).unwrap();
        assert_eq!(single.len(), 3);
        assert_eq!(multi.len(), 4);
    }

    #[test]
    fn unset_speaker_resolves_to_the_voice_default_speaker_for_multi_speaker_voices() {
        let synth_config = RwLock::new(PiperSynthesisConfig::default());
        let (_, speaker) = snapshot_scales_and_speaker(&synth_config, 4, false, 3);
        assert_eq!(speaker, Some(3));
    }

    #[test]
    fn explicit_speaker_overrides_the_default_and_single_speaker_voices_respect_sid_slot() {
        let synth_config = RwLock::new(PiperSynthesisConfig {
            speaker: Some(1),
            ..Default::default()
        });
        assert_eq!(
            snapshot_scales_and_speaker(&synth_config, 4, false, 3).1,
            Some(1)
        );
        assert_eq!(
            snapshot_scales_and_speaker(&synth_config, 1, false, 3).1,
            None
        );
        assert_eq!(
            snapshot_scales_and_speaker(&synth_config, 1, true, 3).1,
            Some(1)
        );
    }

    fn raw<'a>(
        name: &'a str,
        elem_type: Option<TensorElementType>,
        shape: Option<&'a [i64]>,
    ) -> RawGraphInput<'a> {
        RawGraphInput {
            name,
            elem_type,
            shape,
        }
    }

    fn core_inputs() -> [RawGraphInput<'static>; 3] {
        use TensorElementType::{Float32, Int64};
        [
            raw("input", Some(Int64), Some(&[1, -1])),
            raw("input_lengths", Some(Int64), Some(&[1])),
            raw("scales", Some(Float32), Some(&[3])),
        ]
    }

    #[track_caller]
    fn assert_rejected_naming(inputs: &[RawGraphInput<'_>], name: &str) {
        let message = match parse_input_slots(inputs, 1) {
            Err(DengjenError::InvalidConfiguration(message)) => message,
            other => panic!("expected InvalidConfiguration for `{name}`, got {other:?}"),
        };
        assert!(message.contains(name), "{message}");
    }

    #[test]
    fn parse_input_slots_rejects_non_tensor_speaker_embeddings() {
        for name in ["speaker_embedding", "speaker_embeddings"] {
            let mut inputs = core_inputs().to_vec();
            inputs.push(raw(name, None, None));
            assert_rejected_naming(&inputs, name);
        }
    }

    #[test]
    fn parse_input_slots_rejects_mistyped_named_core_inputs() {
        use TensorElementType::{Float32, Int64};

        let wrong = [
            (0, raw("input", Some(Float32), Some(&[1, -1]))),
            (0, raw("input", Some(Int64), Some(&[1]))),
            (0, raw("input", None, None)),
            (1, raw("input_lengths", Some(Int64), Some(&[1, 1]))),
            (1, raw("input_lengths", Some(Float32), Some(&[1]))),
            (2, raw("scales", Some(Int64), Some(&[3]))),
            (2, raw("scales", Some(Float32), Some(&[4]))),
        ];
        for (index, input) in wrong {
            let mut inputs = core_inputs();
            inputs[index] = input;
            assert_rejected_naming(&inputs, input.name);
        }
    }

    fn with_input(extra: RawGraphInput<'static>) -> Vec<RawGraphInput<'static>> {
        let mut inputs = core_inputs().to_vec();
        inputs.push(extra);
        inputs
    }

    #[test]
    fn parse_input_slots_rejects_core_inputs_with_unfillable_fixed_shapes() {
        use TensorElementType::{Float32, Int64};

        let wrong = [
            (0, raw("input", Some(Int64), Some(&[2, -1]))),
            (0, raw("input", Some(Int64), Some(&[1, 0]))),
            (1, raw("input_lengths", Some(Int64), Some(&[2]))),
            (2, raw("scales", Some(Float32), Some(&[0]))),
        ];
        for (index, input) in wrong {
            let mut inputs = core_inputs();
            inputs[index] = input;
            assert_rejected_naming(&inputs, input.name);
        }
    }

    #[test]
    fn parse_input_slots_rejects_optional_inputs_that_cannot_receive_their_tensor() {
        use TensorElementType::{Float32, Int64};

        let too_wide = [1, (MAX_SPEAKER_EMBEDDING_DIM as i64) + 1];
        let wrong = [
            raw("sid", Some(Float32), Some(&[1])),
            raw("sid", Some(Int64), Some(&[2])),
            raw("sid", Some(Int64), Some(&[1, 1])),
            raw("lid", Some(Int64), Some(&[2])),
            raw("lid", None, None),
            raw("speaker_embedding_mask", Some(Float32), Some(&[1, 1])),
            raw("speaker_embedding_mask", Some(Int64), Some(&[1])),
            raw("speaker_embedding_mask", Some(Int64), Some(&[2, 1])),
            raw("speaker_embedding_mask", Some(Int64), Some(&[1, 2])),
            raw("speaker_embedding", Some(Float32), Some(&[1, 0])),
            raw("speaker_embedding", Some(Float32), Some(&[0, 192])),
            raw("prosody_features", None, None),
            raw("prosody_features", Some(Int64), Some(&[0, -1, 3])),
            raw("prosody_features", Some(Int64), Some(&[1, -1, 4])),
            raw("prosody_features", Some(Float32), Some(&[1, -1, 3])),
        ];
        for input in wrong {
            assert_rejected_naming(&with_input(input), input.name);
        }
        let oversized = raw("speaker_embedding", Some(Float32), Some(&too_wide[..]));
        assert_rejected_naming(
            &[core_inputs().as_slice(), &[oversized]].concat(),
            oversized.name,
        );
    }

    #[test]
    fn parse_input_slots_rejects_mistyped_positional_speaker_input() {
        use TensorElementType::{Bool, Int64};

        let wrong = [
            raw("speaker", Some(Bool), Some(&[1])),
            raw("sid", Some(Int64), Some(&[1, 1])),
            raw("sid", Some(Int64), Some(&[2])),
        ];
        for speaker in wrong {
            let inputs = [
                raw("tokens", None, None),
                raw("lengths", None, None),
                raw("scales", None, None),
                speaker,
            ];
            let message = match parse_input_slots(&inputs, 2) {
                Err(DengjenError::InvalidConfiguration(message)) => message,
                other => panic!("expected InvalidConfiguration, got {other:?}"),
            };
            assert!(message.contains(speaker.name), "{message}");
        }
    }

    #[test]
    fn parse_input_slots_accepts_symbolic_optional_dimensions() {
        use TensorElementType::Int64;

        for input in [
            raw("sid", Some(Int64), Some(&[-1])),
            raw("lid", Some(Int64), Some(&[-1])),
            raw("speaker_embedding_mask", Some(Int64), Some(&[-1, -1])),
        ] {
            assert_eq!(parse_input_slots(&with_input(input), 1).unwrap().len(), 4);
        }
    }

    #[test]
    fn parse_input_slots_rejects_a_graph_that_reports_no_inputs() {
        assert!(matches!(
            parse_input_slots(&[], 1),
            Err(DengjenError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn parse_input_slots_requires_sid_for_multi_speaker_voices() {
        assert!(matches!(
            parse_input_slots(&core_inputs(), 2),
            Err(DengjenError::InvalidConfiguration(message)) if message.contains("sid")
        ));
    }

    #[test]
    fn parse_input_slots_validates_named_and_legacy_positional_contracts() {
        use TensorElementType::{Float32, Int64};

        let zs_inputs = [
            raw("input", Some(Int64), Some(&[1, -1])),
            raw("input_lengths", Some(Int64), Some(&[1])),
            raw("scales", Some(Float32), Some(&[3])),
            raw("sid", Some(Int64), Some(&[1])),
            raw("lid", Some(Int64), Some(&[1])),
            raw("prosody_features", Some(Int64), Some(&[1, -1, 3])),
            raw("speaker_embedding", Some(Float32), Some(&[1, 192])),
            raw("speaker_embedding_mask", Some(Int64), Some(&[1, 1])),
        ];
        let slots = parse_input_slots(&zs_inputs, 1).unwrap();
        assert_eq!(
            slots,
            vec![
                VitsInputSlot::PhonemeIds,
                VitsInputSlot::InputLengths,
                VitsInputSlot::Scales,
                VitsInputSlot::SpeakerId,
                VitsInputSlot::LanguageId,
                VitsInputSlot::ProsodyFeatures,
                VitsInputSlot::SpeakerEmbedding(192),
                VitsInputSlot::SpeakerEmbeddingMask,
            ]
        );

        let streaming_plural_embedding = [
            raw("input", Some(Int64), Some(&[1, -1])),
            raw("input_lengths", Some(Int64), Some(&[1])),
            raw("scales", Some(Float32), Some(&[3])),
            raw("speaker_embeddings", Some(Float32), Some(&[1, 256])),
        ];
        assert_eq!(
            parse_input_slots(&streaming_plural_embedding, 1).unwrap(),
            vec![
                VitsInputSlot::PhonemeIds,
                VitsInputSlot::InputLengths,
                VitsInputSlot::Scales,
                VitsInputSlot::SpeakerEmbedding(256),
            ]
        );

        let reordered_dynamic = [
            raw("scales", Some(Float32), Some(&[3])),
            raw("input", Some(Int64), Some(&[1, -1])),
            raw("input_lengths", Some(Int64), Some(&[1])),
            raw("speaker_embedding", Some(Float32), Some(&[-1, -1])),
        ];
        assert_eq!(
            parse_input_slots(&reordered_dynamic, 1).unwrap(),
            vec![
                VitsInputSlot::Scales,
                VitsInputSlot::PhonemeIds,
                VitsInputSlot::InputLengths,
                VitsInputSlot::SpeakerEmbedding(DEFAULT_SPEAKER_EMBEDDING_DIM),
            ]
        );

        // A legacy positional graph naming its 1-D length tensor `input` still loads when all
        // positional tensor types and ranks match `(int64[B, T], int64[B], float32[3])`.
        let typed_legacy_with_input_at_1 = [
            raw("tokens", Some(Int64), Some(&[1, -1])),
            raw("input", Some(Int64), Some(&[1])),
            raw("scales", Some(Float32), Some(&[3])),
        ];
        assert_eq!(
            parse_input_slots(&typed_legacy_with_input_at_1, 1).unwrap(),
            vec![
                VitsInputSlot::PhonemeIds,
                VitsInputSlot::InputLengths,
                VitsInputSlot::Scales,
            ]
        );

        let legacy_custom = [
            raw("tokens", None, None),
            raw("lengths", None, None),
            raw("scales", None, None),
            raw("speaker", None, None),
        ];
        assert_eq!(
            parse_input_slots(&legacy_custom, 2).unwrap(),
            vec![
                VitsInputSlot::PhonemeIds,
                VitsInputSlot::InputLengths,
                VitsInputSlot::Scales,
                VitsInputSlot::SpeakerId,
            ]
        );

        for invalid in [
            &[
                raw("tokens", None, None),
                raw("input", None, None),
                raw("scales", None, None),
            ][..],
            &[
                raw("tokens", Some(Int64), Some(&[1])),
                raw("input", Some(Int64), Some(&[1, -1])),
                raw("scales", Some(Float32), Some(&[3])),
            ][..],
            &[
                raw("input_lengths", None, None),
                raw("tokens", None, None),
                raw("scales", None, None),
            ][..],
            &[raw("input", None, None), raw("input_lengths", None, None)][..],
            &[
                raw("input", None, None),
                raw("input", None, None),
                raw("scales", None, None),
            ][..],
            &[
                raw("input", None, None),
                raw("input_lengths", None, None),
                raw("scales", None, None),
                raw("mystery_tensor", None, None),
            ][..],
        ] {
            assert!(
                matches!(
                    parse_input_slots(invalid, 1),
                    Err(DengjenError::InvalidConfiguration(_))
                ),
                "expected InvalidConfiguration for {invalid:?}"
            );
        }

        let legacy_without_speaker = [
            raw("tokens", None, None),
            raw("lengths", None, None),
            raw("scales", None, None),
        ];
        assert!(matches!(
            parse_input_slots(&legacy_without_speaker, 2),
            Err(DengjenError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn build_vits_inputs_for_slots_populates_prosody_and_rejects_oversized_embeddings() {
        let slots = [
            VitsInputSlot::PhonemeIds,
            VitsInputSlot::InputLengths,
            VitsInputSlot::Scales,
            VitsInputSlot::SpeakerId,
            VitsInputSlot::LanguageId,
            VitsInputSlot::ProsodyFeatures,
            VitsInputSlot::SpeakerEmbedding(256),
            VitsInputSlot::SpeakerEmbeddingMask,
        ];
        let prosody = [[0, 0, 0], [-1, 1, 2], [0, 0, 0]];
        let values = build_vits_inputs_for_slots(
            &slots,
            VitsInferenceParams {
                phoneme_ids: vec![1, 10, 2],
                scales: [0.667, 1.0, 0.8],
                speaker: None,
                default_speaker_id: 0,
                default_language_id: 2,
                prosody_features: Some(&prosody),
            },
        )
        .unwrap();
        assert_eq!(values.len(), 8);

        let extract_prosody = |val: &SessionInputValue<'static>| -> (Vec<i64>, Vec<i64>) {
            let view: &ort::value::ValueRef<'_> = match val {
                SessionInputValue::ViewMut(v) => panic!("expected owned value, got {v:?}"),
                SessionInputValue::View(v) => v,
                SessionInputValue::Owned(v) => {
                    let (shape, data) = v.try_extract_tensor::<i64>().unwrap();
                    return (shape.to_vec(), data.to_vec());
                }
            };
            let (shape, data) = view.try_extract_tensor::<i64>().unwrap();
            (shape.to_vec(), data.to_vec())
        };
        assert_eq!(extract_prosody(&values[3]), (vec![1], vec![0]), "sid");
        assert_eq!(extract_prosody(&values[4]), (vec![1], vec![2]), "lid");
        assert_eq!(extract_prosody(&values[7]), (vec![1, 1], vec![0]), "mask");
        let SessionInputValue::Owned(embedding) = &values[6] else {
            panic!("expected an owned speaker embedding");
        };
        let (embedding_shape, embedding_data) = embedding.try_extract_tensor::<f32>().unwrap();
        assert_eq!(embedding_shape.to_vec(), vec![1, 256]);
        assert_eq!(embedding_data.to_vec(), vec![0.0; 256]);
        let (shape, matched_data) = extract_prosody(&values[5]);
        assert_eq!(shape, vec![1, 3, 3]);
        assert_eq!(matched_data, vec![0, 0, 0, -1, 1, 2, 0, 0, 0]);

        // Untagged phoneme strings (`prosody_features: None`) use an all-zero [1, 3, 3] tensor,
        // while a present but misaligned prosody row slice fails with `PhonemizationError`.
        let untagged_values = build_vits_inputs_for_slots(
            &slots,
            VitsInferenceParams {
                phoneme_ids: vec![1, 10, 2],
                scales: [0.667, 1.0, 0.8],
                speaker: None,
                default_speaker_id: 0,
                default_language_id: 2,
                prosody_features: None,
            },
        )
        .unwrap();
        let (fb_shape, fb_data) = extract_prosody(&untagged_values[5]);
        assert_eq!(fb_shape, vec![1, 3, 3]);
        assert_eq!(fb_data, vec![0; 9]);
        assert_ne!(fb_data, matched_data);

        let mismatched = [[1, 2, 3]];
        assert!(matches!(
            build_vits_inputs_for_slots(
                &slots,
                VitsInferenceParams {
                    phoneme_ids: vec![1, 10, 2],
                    scales: [0.667, 1.0, 0.8],
                    speaker: None,
                    default_speaker_id: 0,
                    default_language_id: 2,
                    prosody_features: Some(&mismatched),
                },
            ),
            Err(DengjenError::PhonemizationError(_))
        ));

        // Oversized embedding dimension fails gracefully before allocation.
        let oversized = [VitsInputSlot::SpeakerEmbedding(
            MAX_SPEAKER_EMBEDDING_DIM + 1,
        )];
        assert!(matches!(
            build_vits_inputs_for_slots(
                &oversized,
                VitsInferenceParams {
                    phoneme_ids: vec![1],
                    scales: [0.667, 1.0, 0.8],
                    speaker: None,
                    default_speaker_id: 0,
                    default_language_id: 0,
                    prosody_features: None,
                },
            ),
            Err(DengjenError::InvalidConfiguration(_))
        ));

        // Same-key OpenJTalk sentences synthesized out of order or after abandoning an earlier
        // occurrence still pass each occurrence's exact prosody rows into the ONNX input tensor.
        let vocab = HashMap::from([
            ("^".to_string(), vec![1]),
            ("$".to_string(), vec![2]),
            ("k".to_string(), vec![32]),
            ("o".to_string(), vec![14]),
        ]);
        let abandoned_a = "^ko$\t0,0,0;0,1,2;1,2,2;0,0,0";
        let out_of_order_b = "^ko$\t0,0,0;-1,1,2;0,2,2;0,0,0";
        let ids_b = crate::config::encode_openjtalk(&vocab, out_of_order_b, 1, 2);
        let ids_a = crate::config::encode_openjtalk(&vocab, abandoned_a, 1, 2);
        assert_eq!(ids_b, vec![1, 32, 14, 2]);
        assert_eq!(ids_a, ids_b);
        let (_, prosody_b) = split_inline_prosody(out_of_order_b);
        let prosody_b = prosody_b.unwrap();
        let b_values = build_vits_inputs_for_slots(
            &slots,
            VitsInferenceParams {
                phoneme_ids: ids_b,
                scales: [0.667, 1.0, 0.8],
                speaker: None,
                default_speaker_id: 0,
                default_language_id: 0,
                prosody_features: prosody_b.as_deref(),
            },
        )
        .unwrap();
        let (b_shape, b_data) = extract_prosody(&b_values[5]);
        assert_eq!(b_shape, vec![1, 4, 3]);
        assert_eq!(b_data, vec![0, 0, 0, -1, 1, 2, 0, 2, 2, 0, 0, 0]);
    }
}
