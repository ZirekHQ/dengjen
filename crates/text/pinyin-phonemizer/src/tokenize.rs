use dengjen_tts_core::{DengjenError, DengjenResult};
use tokenizers::Tokenizer;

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
        let encoding = tokenizer.encode(word, false).map_err(|cause| {
            DengjenError::PhonemizationError(format!(
                "g2pW tokenizer failed to encode {word:?}: {cause}"
            ))
        })?;
        match encoding.get_tokens() {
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
