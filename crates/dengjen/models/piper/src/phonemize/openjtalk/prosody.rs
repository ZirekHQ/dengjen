//! Pitch-accent rows that travel with a phoneme string.
//!
//! A tagged string is `"{phonemes}\t{a1},{a2},{a3};..."`, with one row per phoneme.

use dengjen_tts_core::{DengjenError, DengjenResult};

/// The `[a1, a2, a3]` accent features of one phoneme.
pub(crate) type ProsodyRow = [i64; 3];

/// Returns the visible phonemes without reading any inline prosody trailer.
pub(crate) fn strip_inline_prosody(phonemes: &str) -> &str {
    phonemes
        .split_once('\t')
        .map_or(phonemes, |(clean, _)| clean)
}

/// Splits a phoneme string into its visible phonemes and its prosody rows.
///
/// The rows are `Ok(None)` for a string without a trailer, and a
/// [`DengjenError::PhonemizationError`] for an empty or malformed trailer.
pub(crate) fn split_inline_prosody(
    phonemes: &str,
) -> (&str, DengjenResult<Option<Vec<ProsodyRow>>>) {
    match phonemes.split_once('\t') {
        None => (phonemes, Ok(None)),
        Some((clean, trailer)) => (clean, parse_trailer(trailer).map(Some)),
    }
}

fn parse_trailer(trailer: &str) -> DengjenResult<Vec<ProsodyRow>> {
    if trailer.is_empty() {
        return Err(DengjenError::PhonemizationError(
            "Empty OpenJTalk inline prosody trailer".to_string(),
        ));
    }
    trailer.split(';').map(parse_row).collect()
}

fn parse_row(item: &str) -> DengjenResult<ProsodyRow> {
    parse_triplet(item).ok_or_else(|| {
        DengjenError::PhonemizationError(format!("Malformed OpenJTalk inline prosody row `{item}`"))
    })
}

fn parse_triplet(item: &str) -> Option<ProsodyRow> {
    let (a1, rest) = item.split_once(',')?;
    let (a2, a3) = rest.split_once(',')?;
    Some([a1.parse().ok()?, a2.parse().ok()?, a3.parse().ok()?])
}

#[cfg(any(test, feature = "japanese"))]
pub(super) fn format_sentence_output(
    sentence: String,
    prosody: &[ProsodyRow],
    records_prosody: bool,
) -> String {
    if !records_prosody {
        return sentence;
    }
    let rows: Vec<String> = prosody
        .iter()
        .map(|[a1, a2, a3]| format!("{a1},{a2},{a3}"))
        .collect();
    format!("{sentence}\t{}", rows.join(";"))
}

#[cfg(test)]
mod tests {
    use super::super::test_vocab::v1_11_vocab;
    use super::*;

    #[test]
    fn inline_prosody_preserves_occurrence_identity_for_out_of_order_abandoned_and_long_batches() {
        let vocab = v1_11_vocab();
        let rows_a = vec![[0, 0, 0], [0, 1, 2], [1, 2, 2], [1, 2, 2], [0, 0, 0]];
        let rows_b = vec![[0, 0, 0], [-1, 1, 2], [0, 2, 2], [0, 2, 2], [0, 0, 0]];
        let occ_a = format_sentence_output("^hasi$".to_string(), &rows_a, true);
        let occ_b = format_sentence_output("^hasi$".to_string(), &rows_b, true);

        // Out-of-order synthesis: consuming B before A still yields B's prosody, then A's.
        let (clean_b, parsed_b) = split_inline_prosody(&occ_b);
        assert_eq!(clean_b, "^hasi$");
        assert_eq!(parsed_b.unwrap(), Some(rows_b.clone()));
        let (clean_a, parsed_a) = split_inline_prosody(&occ_a);
        assert_eq!(clean_a, "^hasi$");
        assert_eq!(parsed_a.unwrap(), Some(rows_a.clone()));
        assert_eq!(
            crate::encoding::encode_openjtalk(&vocab, &occ_a, 1, 2),
            crate::encoding::encode_openjtalk(&vocab, &occ_b, 1, 2)
        );

        // Abandoned occurrence: dropping/ignoring the first same-key occurrence does not affect the second.
        let abandoned = format_sentence_output("^hasi$".to_string(), &rows_a, true);
        let kept = format_sentence_output("^hasi$".to_string(), &rows_b, true);
        drop(abandoned);
        assert_eq!(split_inline_prosody(&kept).1.unwrap(), Some(rows_b.clone()));
        // Repeated replay of the same occurrence remains deterministic.
        assert_eq!(split_inline_prosody(&kept).1.unwrap(), Some(rows_b));

        // Long multi-hundred-sentence batches carry each occurrence's prosody without eviction.
        let batch: Vec<String> = (0..200)
            .map(|i| {
                format_sentence_output("^ka$".to_string(), &[[0, 0, 0], [i, 1, 2], [0, 0, 0]], true)
            })
            .collect();
        for (i, item) in batch.iter().enumerate().rev() {
            let (clean, parsed) = split_inline_prosody(item);
            assert_eq!(clean, "^ka$");
            assert_eq!(
                parsed.unwrap(),
                Some(vec![[0, 0, 0], [i as i64, 1, 2], [0, 0, 0]])
            );
        }

        // Voices without `prosody_features` emit plain phoneme strings without a trailer.
        let plain = format_sentence_output("^hasi$".to_string(), &rows_a, false);
        assert_eq!(plain, "^hasi$");
        let (plain_clean, plain_rows) = split_inline_prosody(&plain);
        assert_eq!(plain_clean, "^hasi$");
        assert_eq!(plain_rows.unwrap(), None);

        // Malformed inline trailers return a PhonemizationError rather than silently dropping pitch accent.
        for bad in [
            "^hasi$\t",
            "^hasi$\t0,1",
            "^hasi$\t0,1,2,3",
            "^hasi$\tx,1,2",
        ] {
            let (clean, err) = split_inline_prosody(bad);
            assert_eq!(clean, "^hasi$");
            assert!(
                matches!(err, Err(DengjenError::PhonemizationError(_))),
                "expected PhonemizationError for `{bad}`"
            );
        }
    }
}
