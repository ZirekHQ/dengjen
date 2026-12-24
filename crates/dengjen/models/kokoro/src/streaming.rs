//! Cuts finished audio into chunks for streaming output.

use dengjen_tts_core::{AudioSamples, CancellationToken, DengjenResult};
use std::num::NonZeroUsize;

/// Yields `samples` in chunks of `chunk_len`, the last one possibly shorter, until `cancel_token` is
/// cancelled.
pub(crate) fn stream(
    samples: AudioSamples,
    chunk_len: NonZeroUsize,
    cancel_token: CancellationToken,
) -> impl Iterator<Item = DengjenResult<AudioSamples>> {
    let mut start = 0;
    std::iter::from_fn(move || {
        if cancel_token.is_cancelled() {
            return None;
        }
        let rest = samples.as_slice().get(start..)?;
        let chunk = rest.chunks(chunk_len.get()).next()?;
        start += chunk.len();
        Some(Ok(AudioSamples::new(chunk.to_vec())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks(samples: &[f32], chunk_len: usize) -> Vec<Vec<f32>> {
        let chunk_len = NonZeroUsize::new(chunk_len).unwrap();
        stream(samples.to_vec().into(), chunk_len, CancellationToken::new())
            .map(|chunk| chunk.unwrap().into_vec())
            .collect()
    }

    #[test]
    fn chunks_keep_the_order_and_only_the_last_is_shorter() {
        assert_eq!(chunks(&[1.0, 2.0, 3.0], 2), [vec![1.0, 2.0], vec![3.0]]);
        assert_eq!(chunks(&[1.0, 2.0], 1), [[1.0], [2.0]]);
    }

    #[test]
    fn the_largest_chunk_length_yields_everything_at_once() {
        assert_eq!(chunks(&[1.0, 2.0], usize::MAX), [[1.0, 2.0]]);
    }

    #[test]
    fn no_samples_yield_no_chunk() {
        assert!(chunks(&[], 3).is_empty());
    }

    #[test]
    fn a_cancelled_stream_ends() {
        let cancel_token = CancellationToken::new();
        let chunk_len = NonZeroUsize::new(3).unwrap();
        let mut chunks = stream(vec![0.0; 9].into(), chunk_len, cancel_token.clone());
        assert!(chunks.next().is_some());
        cancel_token.cancel();
        assert!(chunks.next().is_none());
    }
}
