use std::f32::consts::PI;
use std::sync::LazyLock;

#[derive(Debug, PartialEq)]
#[non_exhaustive]
pub enum AudioOpsError {
    InvalidWindowLength(usize),
}

impl std::fmt::Display for AudioOpsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidWindowLength(length) => write!(f, "invalid window length: {length}"),
        }
    }
}

impl std::error::Error for AudioOpsError {}

const CACHED_LENGTHS: [usize; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

static CACHE: LazyLock<[Vec<f32>; 7]> = LazyLock::new(|| CACHED_LENGTHS.map(compute));

/// Returns the Hann window of `length` samples, or [`AudioOpsError::InvalidWindowLength`]
/// when `length` is below 2.
pub(crate) fn hann(length: usize) -> Result<Vec<f32>, AudioOpsError> {
    if length < 2 {
        return Err(AudioOpsError::InvalidWindowLength(length));
    }
    let cached = CACHED_LENGTHS
        .iter()
        .zip(CACHE.iter())
        .find_map(|(&cached_length, window)| (cached_length == length).then(|| window.clone()));
    Ok(cached.unwrap_or_else(|| compute(length)))
}

/// Each value derives from its distance to the nearer edge, so the window is exactly symmetric.
fn compute(length: usize) -> Vec<f32> {
    let step = 2.0 * PI / (length - 1) as f32;
    (0..length)
        .map(|n| 0.5 - 0.5 * (step * n.min(length - 1 - n) as f32).cos())
        .collect()
}
