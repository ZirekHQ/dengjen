//! Splitting of long token sequences.

/// Splits `tokens` into pieces of at most `max_len`, which must not be zero.
///
/// A piece ends after its last `break_id`, or at `max_len` when it holds none. An empty sequence is
/// one empty piece.
pub(crate) fn split_tokens(tokens: &[i64], max_len: usize, break_id: Option<i64>) -> Vec<&[i64]> {
    let mut pieces = Vec::new();
    let mut rest = tokens;
    while rest.len() > max_len {
        let (window, _) = rest.split_at(max_len);
        let (piece, tail) = rest.split_at(piece_len(window, break_id));
        pieces.push(piece);
        rest = tail;
    }
    pieces.push(rest);
    pieces
}

fn piece_len(window: &[i64], break_id: Option<i64>) -> usize {
    window
        .iter()
        .rposition(|&token| Some(token) == break_id)
        .map_or(window.len(), |last_break| last_break + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_sequence_stays_in_one_piece() {
        assert_eq!(split_tokens(&[1, 2, 3], 3, None), [[1, 2, 3]]);
        assert_eq!(split_tokens(&[], 5, None), [[0_i64; 0]]);
    }

    #[test]
    fn a_sequence_without_a_break_is_cut_at_the_limit() {
        let pieces = split_tokens(&[1, 2, 3, 4, 5, 6, 7], 3, None);
        assert_eq!(pieces, [&[1, 2, 3][..], &[4, 5, 6], &[7]]);
    }

    #[test]
    fn a_piece_ends_after_its_last_break() {
        let pieces = split_tokens(&[1, 0, 0, 3, 4, 5, 6], 5, Some(0));
        assert_eq!(pieces, [&[1, 0, 0][..], &[3, 4, 5, 6]]);
    }

    #[test]
    fn no_token_is_lost_or_moved() {
        let tokens: Vec<i64> = (0..1234).map(|n| n % 7).collect();
        let pieces = split_tokens(&tokens, 510, Some(0));
        assert!(pieces.iter().all(|piece| piece.len() <= 510));
        assert_eq!(pieces.concat(), tokens);
    }
}
