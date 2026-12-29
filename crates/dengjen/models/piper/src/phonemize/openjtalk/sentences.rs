//! Japanese sentence splitting, question endings and the empty-result policy.

use dengjen_tts_core::{DengjenError, DengjenResult};

pub(super) fn strip_control_chars(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// Splits text into trimmed, non-empty sentences.
///
/// A cluster of closing marks such as `?!`, `！？`, `。？` or `？～` stays with the sentence it ends.
pub(super) fn split_sentences(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (sentence, after) = rest.split_at(first_sentence_len(rest));
        sentences.push(sentence.trim());
        rest = after;
    }
    sentences.retain(|sentence| !sentence.is_empty());
    sentences
}

fn first_sentence_len(text: &str) -> usize {
    let ending = text
        .char_indices()
        .find(|&(_, c)| c == '\n' || ends_sentence(c));
    let Some((at, mark)) = ending else {
        return text.len();
    };
    let len = at + mark.len_utf8();
    if mark == '\n' {
        return len;
    }
    let (_, rest) = text.split_at(len);
    len + rest.find(|c| !joins_ending(c)).unwrap_or(rest.len())
}

fn ends_sentence(c: char) -> bool {
    matches!(c, '。' | '！' | '？' | '!' | '?')
}

fn joins_ending(c: char) -> bool {
    ends_sentence(c) || matches!(c, '.' | '~' | '～' | '〜')
}

fn is_closing_quote_or_bracket(ch: char) -> bool {
    matches!(
        ch,
        '"' | '\''
            | ')'
            | ']'
            | '}'
            | '）'
            | '］'
            | '｝'
            | '」'
            | '』'
            | '】'
            | '〉'
            | '》'
            | '〕'
            | '\u{201D}'
            | '\u{2019}'
    )
}

/// Returns the voice's end-of-sentence token for the closing marks of `text`.
pub(super) fn question_type(text: &str) -> &'static str {
    let stripped =
        text.trim_end_matches(|c: char| c.is_whitespace() || is_closing_quote_or_bracket(c));
    let mut marks: Vec<char> = stripped.chars().map(ascii_question_punct).collect();
    marks.dedup();
    let mut rev = marks.into_iter().rev();
    match (rev.next(), rev.next()) {
        (Some('!'), Some('?')) | (Some('?'), Some('!')) => "?!",
        (Some('.'), Some('?')) | (Some('?'), Some('.')) => "?.",
        (Some('~'), Some('?')) | (Some('?'), Some('~')) => "?~",
        (Some('?'), _) => "?",
        _ => "$",
    }
}

fn ascii_question_punct(c: char) -> char {
    match c {
        '\u{FF1F}' => '?',
        '\u{FF01}' => '!',
        '\u{3002}' => '.',
        '\u{FF5E}' | '\u{301C}' => '~',
        other => other,
    }
}

/// Rejects text that holds words but produced no sentence, which would synthesize silence.
pub(super) fn require_spoken_sentence(
    text: &str,
    sentences: Vec<String>,
) -> DengjenResult<Vec<String>> {
    if sentences.is_empty() && text.chars().any(char::is_alphanumeric) {
        return Err(DengjenError::PhonemizationError(
            "OpenJTalk produced no phonemes for the input text".to_string(),
        ));
    }
    Ok(sentences)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_type_distinguishes_declarative_and_four_question_endings() {
        assert_eq!(question_type("こんにちは。"), "$");
        assert_eq!(question_type("何もない"), "$");
        assert_eq!(question_type("本当?"), "?");
        assert_eq!(question_type("本当？"), "?");
        assert_eq!(question_type("本当?!"), "?!");
        assert_eq!(question_type("本当！？"), "?!");
        assert_eq!(question_type("本当？！"), "?!");
        assert_eq!(question_type("本当？!"), "?!");
        assert_eq!(question_type("本当!？"), "?!");
        assert_eq!(question_type("そう?."), "?.");
        assert_eq!(question_type("そう。？"), "?.");
        assert_eq!(question_type("そう？。"), "?.");
        assert_eq!(question_type("そう？."), "?.");
        assert_eq!(question_type("行くよね?~"), "?~");
        assert_eq!(question_type("行くよね～？"), "?~");
        assert_eq!(question_type("行くよね？～"), "?~");
        assert_eq!(question_type("行くよね？~"), "?~");
    }

    #[test]
    fn question_type_ignores_repeated_trailing_marks() {
        assert_eq!(question_type("本当？！！"), "?!");
        assert_eq!(question_type("本当！！？？"), "?!");
        assert_eq!(question_type("そう？。。"), "?.");
        assert_eq!(question_type("行くよね？～～"), "?~");
        assert_eq!(question_type("すごい！！"), "$");
    }

    #[test]
    fn split_sentences_keeps_compound_question_endings_attached() {
        let cleaned = strip_control_chars("はい。\0本当？！そう？。\n行くよね？～うん");
        assert_eq!(
            split_sentences(&cleaned),
            vec!["はい。", "本当？！", "そう？。", "行くよね？～", "うん"]
        );
        assert!(split_sentences("  \n\t  ").is_empty());
    }

    #[test]
    fn wave_dash_questions_split_and_classify_like_the_fullwidth_tilde() {
        assert_eq!(question_type("行くよね？〜"), "?~");
        assert_eq!(question_type("行くよね〜？"), "?~");
        assert_eq!(
            split_sentences("行くよね？〜うん"),
            vec!["行くよね？〜", "うん"]
        );
    }

    #[test]
    fn text_with_words_that_yields_no_phonemes_is_an_error_but_punctuation_is_not() {
        assert!(matches!(
            require_spoken_sentence("こんにちは", Vec::new()),
            Err(DengjenError::PhonemizationError(_))
        ));
        assert!(require_spoken_sentence("。！", Vec::new())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn question_type_preserves_question_markers_before_closing_quotes_and_brackets() {
        assert_eq!(question_type("「元気？」"), "?");
        assert_eq!(question_type("「本当？！」"), "?!");
        assert_eq!(question_type("（そう？。）"), "?.");
        assert_eq!(question_type("『えっ？～』"), "?~");
        assert_eq!(question_type("「元気。」"), "$");
    }
}
