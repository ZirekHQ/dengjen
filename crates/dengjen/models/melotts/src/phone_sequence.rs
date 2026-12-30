//! Phones with tones, as text and as network ids.

use dengjen_tts_core::UnknownSymbol;
use std::collections::HashMap;

/// The tone of a phone that has none.
pub(crate) const NO_TONE: &str = "_";

const START: &str = "^";
const END: &str = "$";
const BLANK: &str = "_";
const RESERVED: [&str; 3] = [START, END, BLANK];

fn is_reserved(symbol: &str) -> bool {
    RESERVED.contains(&symbol)
}
const MISSING_SYMBOL_ID: i64 = 0;

/// A phone and its tone.
pub(crate) type PhoneTone = (String, String);

/// Writes a sentence as one `phone:tone` line per phone, the form [`PhoneIds::encode`] reads.
pub(crate) fn sentence_to_text(sentence: &[PhoneTone]) -> String {
    sentence
        .iter()
        .map(|(phone, tone)| format!("{phone}:{tone}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The network input for one sentence. Both lists have the same length.
pub(crate) struct PhoneSequence {
    pub(crate) phones: Vec<i64>,
    pub(crate) tones: Vec<i64>,
}

impl PhoneSequence {
    fn push(&mut self, phone: i64, tone: i64) {
        self.phones.push(phone);
        self.tones.push(tone);
    }
}

/// The phone and tone ids of a voice.
pub(crate) struct PhoneIds {
    phones: HashMap<String, i64>,
    tones: HashMap<String, i64>,
    longest_symbol: usize,
}

impl PhoneIds {
    /// Only the first id of each phone is used. A phone with an empty id list counts as missing.
    pub(crate) fn new(phones: HashMap<String, Vec<i64>>, tones: HashMap<String, i64>) -> Self {
        let phones: HashMap<_, _> = phones
            .into_iter()
            .filter_map(|(symbol, ids)| Some((symbol, *ids.first()?)))
            .collect();
        let longest_symbol = phones.keys().map(|s| s.chars().count()).max().unwrap_or(0);
        Self {
            phones,
            tones,
            longest_symbol,
        }
    }

    /// The start, end and blank symbols that have no id.
    pub(crate) fn missing_symbols(&self) -> Vec<&'static str> {
        RESERVED
            .into_iter()
            .filter(|symbol| !self.phones.contains_key(*symbol))
            .collect()
    }

    /// Encodes the lines of [`sentence_to_text`]. A line without a colon has no tone.
    pub(crate) fn encode(&self, text: &str) -> PhoneSequence {
        let (blank, no_tone) = (self.reserved_id(BLANK), self.tone_id(NO_TONE));
        let mut sequence = PhoneSequence {
            phones: vec![self.reserved_id(START)],
            tones: vec![no_tone],
        };
        for line in text.split('\n') {
            let (phones, tone) = line.rsplit_once(':').unwrap_or((line, NO_TONE));
            let tone = self.tone_id(tone);
            for phone in self.known_phones(phones) {
                sequence.push(phone, tone);
                sequence.push(blank, no_tone);
            }
        }
        sequence.push(self.reserved_id(END), no_tone);
        sequence
    }

    /// The first phone character or whole tone that [`Self::encode`] has no id for, not counting
    /// spaces between phones. A start, end or blank symbol used as a phone is reported too, and so
    /// is a `:` without a tone after it or without a phone that has an id before it.
    pub(crate) fn unknown_symbol(&self, text: &str) -> Option<UnknownSymbol> {
        text.split('\n').find_map(|line| self.unknown_in_line(line))
    }

    /// The phones that [`Self::unknown_symbol`] accepts on their own, sorted.
    pub(crate) fn sound_set(&self) -> Vec<String> {
        let mut symbols: Vec<String> = self
            .phones
            .keys()
            .filter(|phone| !phone.is_empty() && self.unknown_symbol(phone).is_none())
            .cloned()
            .collect();
        symbols.sort_unstable();
        symbols
    }

    fn unknown_in_line(&self, line: &str) -> Option<UnknownSymbol> {
        let parts = line.rsplit_once(':');
        let (phones, tone) = parts.unwrap_or((line, NO_TONE));
        let bare_colon =
            parts.is_some() && (tone.is_empty() || self.known_phones(phones).next().is_none());
        self.unknown_phone(phones)
            .or_else(|| bare_colon.then_some(':'))
            .map(UnknownSymbol::Phoneme)
            .or_else(|| self.unknown_tone(tone))
    }

    fn unknown_phone(&self, phones: &str) -> Option<char> {
        let mut rest = phones;
        while let Some(first) = rest.chars().next() {
            rest = match self.longest_prefix(rest) {
                Some((_, tail)) if !is_reserved(rest.strip_suffix(tail).unwrap_or(rest)) => tail,
                None if first == ' ' => rest.get(first.len_utf8()..).unwrap_or_default(),
                _ => return Some(first),
            };
        }
        None
    }

    fn unknown_tone(&self, tone: &str) -> Option<UnknownSymbol> {
        let known = tone == NO_TONE || self.tones.contains_key(tone);
        (!known).then(|| UnknownSymbol::Tone(tone.to_string()))
    }

    fn reserved_id(&self, symbol: &str) -> i64 {
        self.phones
            .get(symbol)
            .copied()
            .unwrap_or(MISSING_SYMBOL_ID)
    }

    fn tone_id(&self, tone: &str) -> i64 {
        self.tones
            .get(tone)
            .or_else(|| self.tones.get(NO_TONE))
            .copied()
            .unwrap_or(MISSING_SYMBOL_ID)
    }

    /// The ids of the longest symbols in `text`, from left to right. Unknown characters are
    /// skipped.
    fn known_phones<'a>(&'a self, text: &'a str) -> impl Iterator<Item = i64> + 'a {
        let mut rest = text;
        std::iter::from_fn(move || loop {
            if let Some((id, tail)) = self.longest_prefix(rest) {
                rest = tail;
                return Some(id);
            }
            let mut characters = rest.chars();
            characters.next()?;
            rest = characters.as_str();
        })
    }

    fn longest_prefix<'a>(&self, text: &'a str) -> Option<(i64, &'a str)> {
        let ends: Vec<usize> = text
            .char_indices()
            .map(|(start, character)| start + character.len_utf8())
            .take(self.longest_symbol)
            .collect();
        ends.into_iter().rev().find_map(|end| {
            let (symbol, tail) = text.split_at_checked(end)?;
            Some((*self.phones.get(symbol)?, tail))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_outside_the_voice_is_reported_and_spaces_and_tones_are_not() {
        let ids = PhoneIds::new(
            HashMap::from([("a".to_string(), vec![1]), ("sh".to_string(), vec![2])]),
            HashMap::from([("3".to_string(), 3)]),
        );
        assert_eq!(ids.unknown_symbol("a sha"), None);
        assert_eq!(ids.unknown_symbol("sh:3\na:_"), None);
        assert_eq!(
            ids.unknown_symbol("a shz"),
            Some(UnknownSymbol::Phoneme('z'))
        );
        assert_eq!(
            ids.unknown_symbol("a:9"),
            Some(UnknownSymbol::Tone("9".to_string()))
        );
    }

    #[test]
    fn a_colon_without_a_phone_or_a_tone_is_reported() {
        let ids = PhoneIds::new(
            HashMap::from([("a".to_string(), vec![1])]),
            HashMap::from([("3".to_string(), 3)]),
        );
        for text in ["a:", ":3", ":", " :3", "a:3\na:"] {
            assert_eq!(
                ids.unknown_symbol(text),
                Some(UnknownSymbol::Phoneme(':')),
                "{text:?}"
            );
        }
        assert_eq!(ids.unknown_symbol("a\n\na:3"), None);
    }

    #[test]
    fn a_sound_set_holds_only_the_symbols_accepted_alone() {
        let ids = PhoneIds::new(
            ["^", "$", "_", "sh", "a", " ", ".", ":"]
                .map(|symbol| (symbol.to_string(), vec![1]))
                .into(),
            HashMap::from([("3".to_string(), 3)]),
        );
        assert_eq!(ids.sound_set(), [" ", ".", "a", "sh"]);
    }

    #[test]
    fn an_unknown_phone_is_reported_before_a_bare_colon_or_an_unknown_tone() {
        let ids = PhoneIds::new(
            HashMap::from([("a".to_string(), vec![1])]),
            HashMap::from([("3".to_string(), 3)]),
        );
        for text in ["ʘ:", "ʘ:9"] {
            assert_eq!(
                ids.unknown_symbol(text),
                Some(UnknownSymbol::Phoneme('ʘ')),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_space_before_a_colon_is_a_phone_only_when_the_voice_has_it() {
        let tones = HashMap::from([("3".to_string(), 3)]);
        let without = PhoneIds::new(HashMap::from([("a".to_string(), vec![1])]), tones.clone());
        assert_eq!(
            without.unknown_symbol(" :3"),
            Some(UnknownSymbol::Phoneme(':'))
        );
        let with = PhoneIds::new(HashMap::from([(" ".to_string(), vec![1])]), tones);
        assert_eq!(with.unknown_symbol(" :3"), None);
    }

    #[test]
    fn a_longer_phone_that_starts_with_a_reserved_symbol_is_known() {
        let ids = PhoneIds::new(
            ["_", "_a"]
                .map(|symbol| (symbol.to_string(), vec![1]))
                .into(),
            HashMap::new(),
        );
        assert_eq!(ids.unknown_symbol("_a _a"), None);
        assert_eq!(ids.unknown_symbol("_a_"), Some(UnknownSymbol::Phoneme('_')));
        assert_eq!(ids.sound_set(), ["_a"]);
    }

    #[test]
    fn an_unknown_tone_is_named_whole() {
        let ids = PhoneIds::new(
            HashMap::from([("a".to_string(), vec![1])]),
            HashMap::from([("1".to_string(), 1), ("3".to_string(), 3)]),
        );
        let unknown = |text| ids.unknown_symbol(text).map(|symbol| symbol.to_string());
        assert_eq!(unknown("a:12"), Some("tone `12`".to_string()));
        assert_eq!(unknown("a:3\r\n"), Some("tone `3\\r`".to_string()));
    }
}
