//! The g2pW model, which picks the reading of a character that has several.

use crate::tokenize::{tokenize, Tokenized};
use dengjen_tts_core::{DengjenError, DengjenResult};
use ndarray::{Array1, Array2};
use ort::session::Session;
use ort::value::{DynValue, Tensor};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;
use std::sync::Mutex;
use tokenizers::Tokenizer;

const WINDOW_CHARS: usize = 32;
const MAX_TOKENS: usize = 512;
const SPECIAL_TOKENS: usize = 2;

fn load_error(cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::InferenceError(format!(
        "Failed to initialize the g2pW inference session: {cause}"
    ))
}

fn inference_error(cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::InferenceError(format!("g2pW inference failed: {cause}"))
}

/// The model's label list and, for each polyphonic character, the labels it may take.
struct Readings {
    labels: Vec<String>,
    candidates: BTreeMap<char, Vec<usize>>,
}

impl Readings {
    fn new(pairs: &[(char, String)]) -> Self {
        let unique: BTreeSet<&String> = pairs.iter().map(|(_, label)| label).collect();
        let labels: Vec<String> = unique.into_iter().cloned().collect();
        let mut candidates: BTreeMap<char, Vec<usize>> = BTreeMap::new();
        for (c, label) in pairs {
            if let Ok(index) = labels.binary_search(label) {
                candidates.entry(*c).or_default().push(index);
            }
        }
        Self { labels, candidates }
    }

    /// The character's id for the model, and its mask over the labels.
    fn query(&self, c: char) -> Option<(usize, Vec<f32>)> {
        let id = self.candidates.keys().position(|&key| key == c)?;
        let allowed = self.candidates.get(&c)?;
        let mut mask = vec![0.0; self.labels.len()];
        for &label in allowed {
            if let Some(slot) = mask.get_mut(label) {
                *slot = 1.0;
            }
        }
        Some((id, mask))
    }
}

struct Input {
    ids: Vec<i64>,
    position: usize,
    char_id: usize,
    mask: Vec<f32>,
}

/// The part of the tokens that fits the model, centred on `position`.
// RULE-067
fn token_range(count: usize, position: usize) -> Range<usize> {
    let room = MAX_TOKENS - SPECIAL_TOKENS;
    let start = position
        .saturating_sub(room / 2)
        .min(count.saturating_sub(room));
    start..count.min(start + room)
}

fn tensor<T, D>(array: ndarray::Array<T, D>) -> DengjenResult<DynValue>
where
    T: ort::value::PrimitiveTensorElementType + std::fmt::Debug + Clone + 'static,
    D: ndarray::Dimension + 'static,
{
    let tensor = Tensor::from_array(array).map_err(inference_error)?;
    Ok(tensor.into_dyn())
}

fn row<T>(values: Vec<T>) -> DengjenResult<Array2<T>> {
    Array2::from_shape_vec((1, values.len()), values).map_err(inference_error)
}

fn check_shape(shape: &[i64], labels: usize) -> DengjenResult<()> {
    let fail = |message: String| Err(inference_error(message));
    match *shape {
        [1, width] if usize::try_from(width).ok() == Some(labels) => Ok(()),
        [1, width] => fail(format!(
            "g2pW model output width {width} does not match the label count {labels}"
        )),
        [_, _] => fail(format!(
            "expected batch size 1, model produced shape {shape:?}"
        )),
        _ => fail(format!(
            "expected a rank-2 (batch, num_labels) output tensor, got shape {shape:?}"
        )),
    }
}

// RULE-145
fn best_label(shape: &[i64], scores: &[f32], labels: &[String]) -> DengjenResult<String> {
    check_shape(shape, labels.len())?;
    labels
        .iter()
        .zip(scores)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(label, _)| label.clone())
        .ok_or_else(|| inference_error("empty prediction output"))
}

/// The lowercased characters around `at`, and the place of `at` among them.
// RULE-067
fn window(chars: &[char], at: usize) -> (String, usize) {
    let start = at.saturating_sub(WINDOW_CHARS / 2);
    let window = chars
        .iter()
        .take(at.saturating_add(WINDOW_CHARS / 2))
        .skip(start)
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    (window, at - start)
}

type Tensors = Vec<(&'static str, DynValue)>;

fn tensors(input: Input) -> DengjenResult<Tensors> {
    let length = input.ids.len();
    let position = Array1::from_vec(vec![input.position as i64]);
    let char_id = Array1::from_vec(vec![input.char_id as i64]);
    Ok(vec![
        ("input_ids", tensor(row(input.ids)?)?),
        ("token_type_ids", tensor(row(vec![0i64; length])?)?),
        ("attention_mask", tensor(row(vec![1i64; length])?)?),
        ("char_ids", tensor(char_id)?),
        ("position_ids", tensor(position)?),
        ("phoneme_mask", tensor(row(input.mask)?)?),
    ])
}

pub(crate) struct G2pw {
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    readings: Readings,
}

impl G2pw {
    // RULE-202
    pub(crate) fn load(model_dir: &Path, pairs: &[(char, String)]) -> DengjenResult<Self> {
        let session = dengjen_tts_core::session_builder()
            .map_err(load_error)?
            .commit_from_file(model_dir.join("g2pw.onnx"))
            .map_err(load_error)?;
        let tokenizer =
            tokenizers::from_file(model_dir.join("tokenizer.json")).map_err(load_error)?;
        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            readings: Readings::new(pairs),
        })
    }

    pub(crate) fn is_polyphonic(&self, c: char) -> bool {
        self.readings.candidates.contains_key(&c)
    }

    fn id(&self, token: &str, fallback: u32) -> i64 {
        i64::from(self.tokenizer.token_to_id(token).unwrap_or(fallback))
    }

    fn ids(&self, tokens: &[String]) -> Vec<i64> {
        std::iter::once(self.id("[CLS]", 101))
            .chain(tokens.iter().map(|t| self.id(t, 100)))
            .chain([self.id("[SEP]", 102)])
            .collect()
    }

    /// The tokens around `at`, and the index of the token that covers it.
    fn tokenized_window(
        &self,
        chars: &[char],
        at: usize,
    ) -> DengjenResult<(Tokenized, Option<usize>)> {
        let (window, offset) = window(chars, at);
        let tokenized = tokenize(&self.tokenizer, &window)?;
        let token = tokenized.token_of_char.get(offset).copied().flatten();
        Ok((tokenized, token))
    }

    // RULE-067
    fn input(&self, chars: &[char], at: usize, c: char) -> DengjenResult<Input> {
        let (tokenized, token) = self.tokenized_window(chars, at)?;
        let (Some(token), Some((char_id, mask))) = (token, self.readings.query(c)) else {
            return Err(DengjenError::PhonemizationError(format!(
                "g2pW has no token or candidate readings for '{c}'"
            )));
        };
        let range = token_range(tokenized.tokens.len(), token);
        Ok(Input {
            position: token - range.start + 1,
            ids: self.ids(tokenized.tokens.get(range).unwrap_or_default()),
            char_id,
            mask,
        })
    }

    fn run(&self, input: Input) -> DengjenResult<String> {
        let mut session = self.session.lock().map_err(inference_error)?;
        let outputs = session.run(tensors(input)?).map_err(inference_error)?;
        let first = outputs
            .values()
            .next()
            .ok_or_else(|| inference_error("model produced no output tensors"))?;
        let (shape, scores) = first.try_extract_tensor::<f32>().map_err(inference_error)?;
        best_label(shape, scores, &self.readings.labels)
    }

    /// The reading of the polyphonic character `c` at `chars[at]`.
    // RULE-009
    pub(crate) fn read(&self, chars: &[char], at: usize, c: char) -> DengjenResult<String> {
        self.run(self.input(chars, at, c)?)
    }
}
