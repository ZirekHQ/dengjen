//! Groups a message into the sentences that are synthesized one at a time.
//!
//! A screen reader puts a mark after every word. Words synthesized one by one would each start
//! with a delay, so a sentence is synthesized whole and its marks are placed in its audio.

use crate::protocol::MessageKind;
use crate::reply;
use crate::ssml::{self, Piece};

const SENTENCE_ENDS: [char; 6] = ['.', '!', '?', '…', ':', ';'];
/// Text without a sentence end is cut at the first mark after this many characters, so that
/// speech starts before a long list is synthesized whole.
const MAX_CHARS: usize = 400;

/// An index mark `at` characters into its utterance. At the end, it follows the audio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub(crate) at: usize,
    pub(crate) name: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Utterance {
    pub(crate) text: String,
    pub(crate) marks: Vec<Mark>,
}

/// The utterances of one message, or the reply that refuses it. At least one has text.
pub(crate) fn from_message(
    kind: MessageKind,
    lines: &[String],
) -> Result<Vec<Utterance>, &'static str> {
    let text = lines.join("\n");
    let utterances = match kind {
        _ if text.is_empty() => Vec::new(),
        MessageKind::Text if ssml::is_ssml(&text) => sentences(&text),
        MessageKind::Text => vec![unmarked(text)],
        _ if lines.len() > 1 => return Err(reply::MULTIPLE_LINES),
        MessageKind::Char | MessageKind::Key if text == "space" => vec![unmarked(" ".to_owned())],
        _ => vec![unmarked(text)],
    };
    if utterances.iter().all(|utterance| utterance.text.is_empty()) {
        return Err(reply::CANT_SPEAK);
    }
    Ok(utterances)
}

fn unmarked(text: String) -> Utterance {
    Utterance {
        text,
        marks: Vec::new(),
    }
}

fn sentences(ssml: &str) -> Vec<Utterance> {
    let mut finished = Vec::new();
    let mut draft = Draft::default();
    for piece in ssml::split(ssml) {
        match piece {
            Piece::Mark(name) => draft.mark(name),
            Piece::Text(text) => finished.extend(draft.next(&text)),
        }
    }
    finished.push(draft.finish());
    finished.retain(|utterance| !utterance.text.is_empty() || !utterance.marks.is_empty());
    finished
}

/// An utterance being built, untrimmed. The lengths are in characters.
#[derive(Default)]
struct Draft {
    text: String,
    marks: Vec<Mark>,
    length: usize,
    /// The length without the whitespace at the end.
    spoken_length: usize,
    ends_sentence: bool,
}

impl Draft {
    /// Adds text. When the utterance was already complete, the text starts a new one, and the
    /// complete one is returned.
    fn next(&mut self, text: &str) -> Option<Utterance> {
        let starts_new = self.is_complete() && !text.trim().is_empty();
        let finished = starts_new.then(|| std::mem::take(self).finish());
        self.push(text);
        finished
    }

    fn push(&mut self, text: &str) {
        let spoken = text.trim_end();
        if !spoken.is_empty() {
            self.spoken_length = self.length + spoken.chars().count();
            self.ends_sentence = spoken.ends_with(SENTENCE_ENDS);
        }
        self.length += text.chars().count();
        self.text.push_str(text);
    }

    fn mark(&mut self, name: String) {
        let at = self.spoken_length;
        self.marks.push(Mark { at, name });
    }

    fn is_complete(&self) -> bool {
        self.ends_sentence || self.length >= MAX_CHARS
    }

    fn finish(self) -> Utterance {
        let leading = self.text.chars().take_while(|c| c.is_whitespace()).count();
        let shifted = |mark: Mark| Mark {
            at: mark.at.saturating_sub(leading),
            ..mark
        };
        Utterance {
            text: self.text.trim().to_owned(),
            marks: self.marks.into_iter().map(shifted).collect(),
        }
    }
}
