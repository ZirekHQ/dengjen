//! Checks the model output shape and picks a class per letter.

use super::inference_error;
use dengjen_tts_core::DengjenResult;
use ort::value::{DynValue, Shape};

/// Returns `expected_classes` when the output has shape `[1, seq_len, expected_classes]`.
///
/// # Errors
///
/// [`dengjen_tts_core::DengjenError::InferenceError`] for any other shape.
pub fn num_classes(shape: &Shape, seq_len: usize, expected_classes: usize) -> DengjenResult<usize> {
    let &[batch, length, classes] = &shape[..] else {
        return rejected("a rank-3 output tensor, got shape", shape);
    };
    check_leading(batch, length, seq_len, shape)?;
    check_classes(classes, expected_classes, shape)
}

fn check_classes(classes: i64, expected_classes: usize, shape: &Shape) -> DengjenResult<usize> {
    match usize::try_from(classes) {
        Err(_) => rejected(
            "a non-negative class dimension, model produced shape",
            shape,
        ),
        Ok(found) if found != expected_classes => {
            let expected = format!("{expected_classes} classes, model produced shape");
            rejected(&expected, shape)
        }
        Ok(found) => Ok(found),
    }
}

fn check_leading(batch: i64, length: i64, seq_len: usize, shape: &Shape) -> DengjenResult<()> {
    if batch != 1 {
        return rejected("batch size 1, model produced shape", shape);
    }
    if usize::try_from(length) != Ok(seq_len) {
        let expected = format!("output sequence length {seq_len}, model produced shape");
        return rejected(&expected, shape);
    }
    Ok(())
}

fn rejected<T>(expectation: &str, shape: &Shape) -> DengjenResult<T> {
    Err(inference_error(format!("expected {expectation} {shape:?}")))
}

/// The highest-scoring class at each position; a tie takes the last one.
pub(super) fn best_classes(
    head: &DynValue,
    seq_len: usize,
    mark_count: usize,
) -> DengjenResult<Vec<usize>> {
    let (shape, scores) = head.try_extract_tensor::<f32>().map_err(inference_error)?;
    let classes = num_classes(shape, seq_len, mark_count + 1)?;
    Ok(scores.chunks_exact(classes).map(argmax).collect())
}

fn argmax(row: &[f32]) -> usize {
    row.iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or(0, |(class, _)| class)
}
