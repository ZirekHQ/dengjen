use dengjen_tts_core::{DengjenError, DengjenResult};
use tokenizers::{EncodeOptions, Tokenizer};

const UNKNOWN: &str = "[UNK]";

/// The tokens of a text, and for each character the index of the token that covers it.
#[derive(Default)]
pub(crate) struct Tokenized {
    pub(crate) tokens: Vec<String>,
    pub(crate) token_of_char: Vec<Option<usize>>,
}

/// Splits into runs of ASCII letters and digits, and single other characters.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = if first.is_ascii_alphanumeric() {
            rest.find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (word, tail) = rest.split_at(end);
        rest = tail;
        Some(word)
    })
}

fn encode_error(word: &str, cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::PhonemizationError(format!("g2pW tokenizer failed to encode {word:?}: {cause}"))
}

/// The word pieces of `word`, without the special tokens that frame a sentence.
fn pieces(tokenizer: &Tokenizer, word: &str) -> DengjenResult<Vec<String>> {
    let encodings = tokenizer
        .encode(word, &EncodeOptions::no_specials())
        .wait()
        .map_err(|cause| encode_error(word, cause))?;
    encodings
        .iter()
        .flat_map(|encoding| encoding.ids())
        .map(|&id| {
            tokenizer
                .id_to_token(id)
                .ok_or_else(|| encode_error(word, format_args!("token id {id} has no text")))
        })
        .collect()
}

impl Tokenized {
    fn cover(&mut self, token: &str, chars: usize) {
        let index = self.tokens.len();
        self.tokens.push(token.to_string());
        self.token_of_char
            .extend(std::iter::repeat_n(Some(index), chars));
    }

    fn add_pieces(&mut self, word: &str, pieces: &[String]) {
        let end = self.token_of_char.len() + word.chars().count();
        for piece in pieces {
            let text = piece.strip_prefix("##").unwrap_or(piece);
            self.cover(piece, text.chars().count());
        }
        self.token_of_char.resize(end, None);
    }

    fn add(&mut self, tokenizer: &Tokenizer, word: &str) -> DengjenResult<()> {
        if word == " " {
            self.token_of_char.push(None);
            return Ok(());
        }
        match pieces(tokenizer, word)?.as_slice() {
            [] => self.cover(UNKNOWN, word.chars().count()),
            [only] if only == UNKNOWN => self.cover(UNKNOWN, word.chars().count()),
            pieces => self.add_pieces(word, pieces),
        }
        Ok(())
    }
}

pub(crate) fn tokenize(tokenizer: &Tokenizer, text: &str) -> DengjenResult<Tokenized> {
    words(text).try_fold(Tokenized::default(), |mut tokenized, word| {
        tokenized.add(tokenizer, word)?;
        Ok(tokenized)
    })
}

#[cfg(test)]
mod tests {
    use super::tokenize;
    use tokenizers::Tokenizer;

    fn word_pieces() -> Tokenizer {
        tokenizers::from_str(
            r###"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":null,"post_processor":null,"decoder":null,"model":{"type":"WordPiece","unk_token":"[UNK]","continuing_subword_prefix":"##","max_input_chars_per_word":100,"vocab":{"[UNK]":0,"a":1,"##bc":2}}}"###,
        )
        .expect("tokenizer")
    }

    #[test]
    fn each_character_of_a_word_points_at_the_piece_that_covers_it() {
        let tokenized = tokenize(&word_pieces(), "abc a").expect("tokenize");
        assert_eq!(tokenized.tokens, ["a", "##bc", "a"]);
        assert_eq!(
            tokenized.token_of_char,
            [Some(0), Some(1), Some(1), None, Some(2)]
        );
    }

    #[test]
    fn an_unknown_word_is_one_token_for_all_its_characters() {
        let tokenized = tokenize(&word_pieces(), "xyz").expect("tokenize");
        assert_eq!(tokenized.tokens, ["[UNK]"]);
        assert_eq!(tokenized.token_of_char, [Some(0); 3]);
    }

    #[test]
    fn a_bert_tokenizer_normalizes_words_and_adds_no_special_tokens() {
        let bert = tokenizers::from_str(
            r###"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":{"type":"BertNormalizer","clean_text":true,"handle_chinese_chars":true,"strip_accents":null,"lowercase":true},"pre_tokenizer":{"type":"BertPreTokenizer"},"post_processor":{"type":"TemplateProcessing","single":[{"SpecialToken":{"id":"[CLS]","type_id":0}},{"Sequence":{"id":"A","type_id":0}},{"SpecialToken":{"id":"[SEP]","type_id":0}}],"pair":[{"Sequence":{"id":"A","type_id":0}},{"Sequence":{"id":"B","type_id":1}}],"special_tokens":{"[CLS]":{"id":"[CLS]","ids":[3],"tokens":["[CLS]"]},"[SEP]":{"id":"[SEP]","ids":[4],"tokens":["[SEP]"]}}},"decoder":null,"model":{"type":"WordPiece","unk_token":"[UNK]","continuing_subword_prefix":"##","max_input_chars_per_word":100,"vocab":{"[UNK]":0,"a":1,"##bc":2,"[CLS]":3,"[SEP]":4,"中":5}}}"###,
        )
        .expect("tokenizer");
        let tokenized = tokenize(&bert, "中ABC").expect("tokenize");
        assert_eq!(tokenized.tokens, ["中", "a", "##bc"]);
        assert_eq!(
            tokenized.token_of_char,
            [Some(0), Some(1), Some(2), Some(2)]
        );
    }
}
