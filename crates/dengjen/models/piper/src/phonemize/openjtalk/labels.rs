//! OpenJTalk labels to the phoneme string of a voice.
//!
//! A label looks like `xx^xx-k+o=xx/A:-1+1+2/B:...`: the phoneme stands between `-` and `+`, and
//! the accent features `a1+a2+a3` follow `/A:`.

use super::prosody::ProsodyRow;
use super::sentences::question_type;
use super::tokens::{apply_n_phoneme_rules, token_to_char};
use dengjen_tts_core::{DengjenError, DengjenResult};
use std::collections::HashMap;

/// Accent markers a voice may omit from its `phoneme_id_map`.
const OPTIONAL_MARKS: [char; 3] = ['[', ']', '#'];
const NO_ACCENT: ProsodyRow = [0, 0, 0];

type TokenRow<'a> = (&'a str, ProsodyRow);

/// Returns `Ok(None)` when the labels hold no spoken phoneme, and an error when the voice
/// cannot encode a phoneme that is not an optional accent marker.
pub(super) fn labels_to_sentence_for_vocab(
    labels: &[String],
    text: &str,
    phoneme_id_map: &HashMap<String, Vec<i64>>,
) -> DengjenResult<Option<(String, Vec<ProsodyRow>)>> {
    let Some(chars) = labels_to_chars_with_prosody(labels, text) else {
        return Ok(None);
    };
    let mut sentence = String::with_capacity(chars.len() * 3);
    let mut prosody = Vec::with_capacity(chars.len());
    for (ch, row) in chars {
        match resolve_char_for_vocab(ch, phoneme_id_map) {
            Some(resolved) => {
                sentence.push(resolved);
                prosody.push(row);
            }
            None if OPTIONAL_MARKS.contains(&ch) => {}
            None => return Err(unmapped_phoneme(ch)),
        }
    }
    Ok((!sentence.is_empty()).then_some((sentence, prosody)))
}

/// Marks pitch accents with the Kurihara method and pairs each character with its accent features.
///
/// Returns `None` when the labels hold only silences and pauses.
fn labels_to_chars_with_prosody(labels: &[String], text: &str) -> Option<Vec<(char, ProsodyRow)>> {
    let phonemes = || labels.iter().filter_map(|label| parse_phoneme(label));
    if phonemes().all(|phoneme| matches!(phoneme, "sil" | "pau")) {
        return None;
    }
    let (mut tokens, prosody): (Vec<&str>, Vec<ProsodyRow>) = (0..labels.len())
        .flat_map(|at| label_tokens(labels, at, text))
        .unzip();
    apply_n_phoneme_rules(&mut tokens);
    let rows = tokens.into_iter().zip(prosody);
    Some(
        rows.filter_map(|(token, row)| Some((token_to_char(token)?, row)))
            .collect(),
    )
}

fn label_tokens<'a>(labels: &'a [String], at: usize, text: &str) -> Vec<TokenRow<'a>> {
    let Some((label, phoneme)) = labels.get(at).and_then(|l| Some((l, parse_phoneme(l)?))) else {
        return Vec::new();
    };
    match phoneme {
        "sil" if at == 0 => vec![("^", NO_ACCENT)],
        "sil" if at + 1 == labels.len() => vec![(question_type(text), NO_ACCENT)],
        "sil" => Vec::new(),
        "pau" => vec![("_", NO_ACCENT)],
        _ => spoken_tokens(phoneme, label, labels.get(at + 1)),
    }
}

fn spoken_tokens<'a>(phoneme: &'a str, label: &str, next: Option<&String>) -> Vec<TokenRow<'a>> {
    let Some(accent) = parse_accent(label) else {
        return vec![(phoneme, NO_ACCENT)];
    };
    let next_a2 = next
        .and_then(|label| parse_accent(label))
        .map_or(-1, |[_, a2, _]| a2);
    let marks = accent_marks(accent, next_a2).map(|mark| (mark, NO_ACCENT));
    std::iter::once((phoneme, accent)).chain(marks).collect()
}

fn accent_marks([a1, a2, a3]: ProsodyRow, next_a2: i64) -> impl Iterator<Item = &'static str> {
    [
        (a1 == 0 && next_a2 == a2 + 1, "]"),
        (a2 == a3 && next_a2 == 1, "#"),
        (a2 == 1 && next_a2 == 2, "["),
    ]
    .into_iter()
    .filter_map(|(applies, mark)| applies.then_some(mark))
}

fn parse_phoneme(label: &str) -> Option<&str> {
    let (_, after_dash) = label.split_once('-')?;
    let (phoneme, _) = after_dash.split_once('+')?;
    (!phoneme.is_empty()).then_some(phoneme)
}

fn parse_accent(label: &str) -> Option<ProsodyRow> {
    let (_, after_a) = label.split_once("/A:")?;
    let (features, _) = after_a.split_once('/')?;
    let (a1, rest) = features.split_once('+')?;
    let (a2, a3) = rest.split_once('+')?;
    Some([a1.parse().ok()?, a2.parse().ok()?, a3.parse().ok()?])
}

/// Returns `ch`, or the character the voice uses instead of it. A voice without a map takes all.
fn resolve_char_for_vocab(ch: char, phoneme_id_map: &HashMap<String, Vec<i64>>) -> Option<char> {
    if phoneme_id_map.is_empty() {
        return Some(ch);
    }
    crate::encoding::resolve_openjtalk_symbol(phoneme_id_map, ch).map(|(resolved, _)| resolved)
}

fn unmapped_phoneme(ch: char) -> DengjenError {
    DengjenError::PhonemizationError(format!(
        "Voice `phoneme_id_map` has no entry for phoneme `{ch}` (U+{:04X})",
        u32::from(ch)
    ))
}

#[cfg(test)]
mod tests {
    use super::super::test_vocab::{css10_ja_v1_0_vocab, v1_11_vocab};
    use super::*;

    #[test]
    fn kurihara_labels_emit_accent_marks_pau_pua_and_aligned_prosody() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-k+xx=xx/A:-1+1+2/B:xx".to_string(),
            "xx^xx-o+xx=xx/A:0+2+2/B:xx".to_string(),
            "xx^xx-pau+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-N+xx=xx/A:0+1+2/B:xx".to_string(),
            "xx^xx-ky+xx=xx/A:1+2+2/B:xx".to_string(),
            "xx^xx-U+xx=xx/A:1+2+2/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];

        let vocab_v111 = v1_11_vocab();
        let (sentence_v111, prosody_v111) =
            labels_to_sentence_for_vocab(&labels, "テスト？！", &vocab_v111)
                .unwrap()
                .unwrap();
        let ids_v111 = crate::encoding::encode_openjtalk(&vocab_v111, &sentence_v111, 1, 2);
        assert_eq!(ids_v111.len(), prosody_v111.len());
        assert!(sentence_v111.starts_with('^'));
        assert!(sentence_v111.ends_with('\u{E016}'));
        assert!(sentence_v111.contains('['));
        assert!(sentence_v111.contains(']'));
        assert!(sentence_v111.contains('_'));
        assert!(sentence_v111.contains('\u{E01B}')); // N_ng before ky
        assert!(sentence_v111.contains('\u{E006}')); // ky
        assert!(sentence_v111.contains('U'));
        assert_eq!(prosody_v111[0], [0, 0, 0]); // ^
        assert_eq!(prosody_v111[1], [-1, 1, 2]); // k

        // On legacy 53-symbol css10_ja: N_ng -> N, U -> u, ?! -> ?
        let vocab_v10 = css10_ja_v1_0_vocab();
        let (sentence_v10, prosody_v10) =
            labels_to_sentence_for_vocab(&labels, "テスト？！", &vocab_v10)
                .unwrap()
                .unwrap();
        let ids_v10 = crate::encoding::encode_openjtalk(&vocab_v10, &sentence_v10, 1, 2);
        assert_eq!(ids_v10.len(), prosody_v10.len());
        assert!(sentence_v10.ends_with('?'));
        assert!(sentence_v10.contains('N'));
        assert!(!sentence_v10.contains('\u{E01B}'));
        assert!(sentence_v10.contains('u'));
        assert!(!sentence_v10.contains('U'));
    }

    #[test]
    fn silence_only_labels_produce_no_sentence() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-pau+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];
        assert!(labels_to_chars_with_prosody(&labels, "。").is_none());
    }

    #[test]
    fn a_phoneme_missing_from_the_voice_map_is_an_error_naming_it() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-k+xx=xx/A:-1+1+2/B:xx".to_string(),
            "xx^xx-o+xx=xx/A:0+2+2/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];
        let mut vocab = v1_11_vocab();
        vocab.remove("k");
        let message = match labels_to_sentence_for_vocab(&labels, "こ", &vocab) {
            Err(DengjenError::PhonemizationError(message)) => message,
            other => panic!("expected PhonemizationError, got {other:?}"),
        };
        assert!(message.contains("`k`"), "{message}");
    }

    #[test]
    fn accent_marks_missing_from_the_voice_map_are_dropped_with_their_prosody() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-k+xx=xx/A:0+1+2/B:xx".to_string(),
            "xx^xx-o+xx=xx/A:1+2+2/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];
        let mut vocab = v1_11_vocab();
        for mark in ["[", "]", "#"] {
            vocab.remove(mark);
        }
        let (sentence, prosody) = labels_to_sentence_for_vocab(&labels, "こ", &vocab)
            .unwrap()
            .unwrap();
        assert_eq!(sentence, "^ko$");
        assert_eq!(prosody.len(), 4);
    }
}
