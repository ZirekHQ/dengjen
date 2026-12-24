//! Spacing and punctuation between Japanese words.

use super::moras::{is_tail, moras_to_phonemes, pron_to_moras};
use dengjen_tts_core::japanese::NjdWord;

const OPENING: &str = "(“";
const CLOSING: &str = "!),.:;?”";
const PUNCTUATION: &str = "!\"(),.:;?—“”…";
const MIDDLE_DOT: &str = "・";
const LONG_VOWEL: &str = "ー";
const MORAIC_N: &str = "ン";

enum Sound {
    Moras {
        phonemes: String,
        joined: bool,
    },
    Punctuation(String),
    /// A word without a pronunciation. It adds nothing, but the next word does not chain to it.
    Unread,
}

struct Token {
    sound: Sound,
    space_after: bool,
}

/// The phonemes of a sentence, before [`super::moras::fit_to_vocab`].
pub(super) fn phonemes(words: &[NjdWord]) -> String {
    let tokens = words.iter().fold(Vec::new(), |mut tokens, word| {
        push_word(&mut tokens, word);
        tokens
    });
    let joined = tokens.iter().fold(String::new(), |mut out, token| {
        push_token(&mut out, token);
        out
    });
    joined.trim_end().to_string()
}

fn push_word(tokens: &mut Vec<Token>, word: &NjdWord) {
    let surface = ascii_punctuation(&word.surface);
    let moras = moras(word);
    if surface.trim().is_empty() || (moras.is_empty() && surface == MIDDLE_DOT) {
        set_space_after_last(tokens, true);
    } else if let Some(first) = moras.first() {
        let sound = Sound::Moras {
            phonemes: moras_to_phonemes(&moras),
            joined: first == MORAIC_N || is_chained(tokens, word, first),
        };
        tokens.push(Token::new(sound));
    } else if surface.chars().all(|c| PUNCTUATION.contains(c)) {
        push_punctuation(tokens, surface);
    } else {
        tokens.push(Token::new(Sound::Unread));
    }
}

fn moras(word: &NjdWord) -> Vec<String> {
    if word.mora_size == 0 {
        return Vec::new();
    }
    pron_to_moras(&word.pron)
}

fn is_chained(tokens: &[Token], word: &NjdWord, first_mora: &str) -> bool {
    let after_moras = tokens
        .last()
        .is_some_and(|token| matches!(token.sound, Sound::Moras { .. }));
    after_moras && (word.chain_flag || first_mora == LONG_VOWEL)
}

fn push_punctuation(tokens: &mut Vec<Token>, surface: String) {
    let closes = surface.ends_with(|c| CLOSING.contains(c));
    if closes {
        set_space_after_last(tokens, false);
    } else if surface.ends_with(|c| OPENING.contains(c)) {
        set_space_after_last(tokens, true);
    }
    tokens.push(Token {
        sound: Sound::Punctuation(surface),
        space_after: closes,
    });
}

fn set_space_after_last(tokens: &mut [Token], space_after: bool) {
    if let Some(last) = tokens.last_mut() {
        last.space_after = space_after;
    }
}

fn push_token(out: &mut String, token: &Token) {
    let text = match &token.sound {
        Sound::Unread => return,
        Sound::Punctuation(text) => text,
        Sound::Moras { phonemes, joined } => {
            if !joined && out.ends_with(is_tail) {
                out.push(' ');
            }
            phonemes
        }
    };
    out.push_str(text);
    if token.space_after {
        out.push(' ');
    }
}

impl Token {
    fn new(sound: Sound) -> Self {
        Self {
            sound,
            space_after: false,
        }
    }
}

fn ascii_punctuation(surface: &str) -> String {
    surface
        .chars()
        .map(|c| match c {
            '«' | '〈' | '《' | '「' | '『' | '【' => '“',
            '»' | '〉' | '》' | '」' | '』' | '】' => '”',
            '、' | '，' => ',',
            '。' | '．' => '.',
            '！' => '!',
            '（' => '(',
            '）' => ')',
            '：' => ':',
            '；' => ';',
            '？' => '?',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(surface: &str, pron: &str, mora_size: usize, chain_flag: bool) -> NjdWord {
        NjdWord {
            surface: surface.into(),
            pron: pron.into(),
            mora_size,
            chain_flag,
        }
    }

    fn read(surface: &str, pron: &str) -> NjdWord {
        word(surface, pron, pron.chars().count(), false)
    }

    fn mark(surface: &str) -> NjdWord {
        word(surface, "、", 0, false)
    }

    fn hai() -> NjdWord {
        read("はい", "ハイ")
    }

    #[test]
    fn words_are_separated_by_a_space() {
        assert_eq!(
            phonemes(&[read("私", "ワタシ"), read("猫", "ネコ")]),
            "wataɕi neko"
        );
    }

    #[test]
    fn a_chained_word_joins_the_word_before_it() {
        let words = [read("食べ", "タベ"), word("ます", "マス", 2, true)];
        assert_eq!(phonemes(&words), "tabemasu");
    }

    #[test]
    fn a_long_vowel_and_a_moraic_n_join_the_word_before_them() {
        assert_eq!(phonemes(&[read("あり", "アリ"), read("ー", "ー")]), "ariː");
        assert_eq!(phonemes(&[read("本", "ホン"), read("ん", "ン")]), "hoɴɴ");
    }

    #[test]
    fn a_closing_mark_joins_the_word_before_it_and_adds_a_space() {
        assert_eq!(phonemes(&[hai(), mark("、"), hai()]), "hai, hai");
        assert_eq!(
            phonemes(&[hai(), mark("，"), hai(), mark("．")]),
            "hai, hai."
        );
        assert_eq!(phonemes(&[mark("。")]), ".");
    }

    #[test]
    fn an_opening_mark_has_a_space_before_it_and_none_after() {
        let words = [hai(), mark("「"), hai(), mark("」"), hai()];
        assert_eq!(phonemes(&words), "hai “hai” hai");
    }

    #[test]
    fn other_marks_add_no_space() {
        assert_eq!(phonemes(&[hai(), mark("…"), hai()]), "hai…hai");
    }

    #[test]
    fn a_middle_dot_and_a_blank_become_a_space() {
        assert_eq!(phonemes(&[mark("("), mark("・"), hai()]), "( hai");
        assert_eq!(phonemes(&[hai(), read("　", "ハイ"), mark("…")]), "hai …");
    }

    #[test]
    fn an_unread_word_is_dropped_and_ends_the_chain() {
        let words = [
            hai(),
            word("ABC", "", 0, false),
            word("ます", "マス", 2, true),
        ];
        assert_eq!(phonemes(&words), "hai masu");
    }

    #[test]
    fn no_words_are_an_empty_string() {
        assert_eq!(phonemes(&[]), "");
    }
}
