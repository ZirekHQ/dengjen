//! Spells numbers, signs and units in Chinese characters.

mod parse;
mod words;

use parse::{currency_word, is_minus, quantity, Quantity, Unit};

impl Quantity {
    fn words(&self) -> String {
        let mut spoken = if self.year {
            words::digits(&self.integer)
        } else {
            words::integer(&self.integer)
        };
        for fraction in &self.fraction {
            spoken.push('点');
            spoken.push_str(&words::digits(fraction));
        }
        spoken
    }

    /// `cold` selects the temperature wording of a minus sign.
    // RULE-068, RULE-069
    fn spoken(&self, cold: bool) -> String {
        let sign = match (self.negative, cold) {
            (false, _) => "",
            (true, true) => "零下",
            (true, false) => "负",
        };
        let body = match self.unit {
            Some(Unit::Percent) => format!("百分之{}", self.words()),
            Some(Unit::Celsius) => format!("{}度", self.words()),
            None => self.words(),
        };
        let currency = self.currency.unwrap_or_default();
        format!("{sign}{body}{}{currency}", self.magnitude)
    }

    fn alone(&self) -> String {
        self.spoken(self.unit == Some(Unit::Celsius))
    }
}

/// Fills in the percent sign, currency and year that one end of a range omits.
fn share(from: &mut Quantity, to: &mut Quantity, before_year: bool) {
    if from.unit.is_none() && to.unit == Some(Unit::Percent) {
        from.unit = to.unit;
    }
    let takes_percent = to.currency.is_none() && to.magnitude.is_empty() && !before_year;
    if to.unit.is_none() && from.unit == Some(Unit::Percent) && takes_percent {
        to.unit = from.unit;
    }
    if to.currency.is_none() {
        to.currency = from.currency.take();
    }
    from.year |= to.year && from.could_be_year();
}

fn range(mut from: Quantity, mut to: Quantity, before_year: bool) -> String {
    let cold = from
        .unit
        .or(to.unit)
        .is_some_and(|unit| unit == Unit::Celsius);
    share(&mut from, &mut to, before_year);
    format!("{}到{}", from.spoken(cold), to.spoken(cold))
}

fn hyphenated(chain: &[Quantity]) -> String {
    let spoken: Vec<String> = chain.iter().map(Quantity::alone).collect();
    spoken.join("-")
}

/// Two hyphenated quantities are a range; a longer chain, such as a date, has no range word.
fn spoken_chain(mut chain: Vec<Quantity>, after: &[char]) -> String {
    if chain.len() == 2 {
        if let (Some(to), Some(from)) = (chain.pop(), chain.pop()) {
            return range(from, to, starts_with_word(after, "年"));
        }
    }
    hyphenated(&chain)
}

/// Reads the quantities joined by hyphens at the start of `text`.
fn chain(text: &[char], can_group: bool) -> Option<(Vec<Quantity>, &[char])> {
    let (first, mut rest) = quantity(text, can_group)?;
    let mut found = vec![first];
    while let Some((_, tail)) = rest.split_first().filter(|(c, _)| is_minus(**c)) {
        let Some((next, after)) = quantity(tail, true) else {
            break;
        };
        found.push(next);
        rest = after;
    }
    Some((found, rest))
}

fn ascii_form(c: char) -> char {
    match c {
        '０'..='９' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
        '－' => '-',
        _ => c,
    }
}

fn fold_width(text: &str) -> Vec<char> {
    let mut chars: Vec<char> = text.chars().map(ascii_form).collect();
    let points: Vec<usize> = chars
        .windows(3)
        .enumerate()
        .filter(|(_, w)| matches!(w, [a, '．', b] if a.is_ascii_digit() && b.is_ascii_digit()))
        .map(|(start, _)| start + 1)
        .collect();
    for at in points {
        if let Some(c) = chars.get_mut(at) {
            *c = '.';
        }
    }
    chars
}

/// The currency word the reading of the chain ends with.
fn closing_currency(found: &[Quantity]) -> Option<&'static str> {
    match found {
        [from, to] => to.currency.or(from.currency),
        _ => found.last().and_then(|quantity| quantity.currency),
    }
}

fn starts_with_word(text: &[char], word: &str) -> bool {
    let mut rest = text.iter().skip_while(|&&c| c == ' ');
    word.chars().all(|c| rest.next() == Some(&c))
}

/// Speaks the chain, leaving out a closing currency word that the text after it already writes.
fn without_repeated_currency(found: Vec<Quantity>, after: &[char]) -> String {
    let written = closing_currency(&found).filter(|word| starts_with_word(after, word));
    let mut spoken = spoken_chain(found, after);
    if let Some(kept) = written.and_then(|word| spoken.strip_suffix(word)) {
        spoken.truncate(kept.len());
    }
    spoken
}

/// Words after which a hyphenated number is a value, not the number in a name.
const VALUE_WORDS: [&str; 9] = ["气温", "温度", "为", "是", "到", "至", "约", "从", "零下"];

/// Units written as words, which make the number before them a value.
const UNIT_WORDS: [&str; 2] = ["度", "元"];

fn is_measured(found: &[Quantity], after: &[char]) -> bool {
    let marked = |quantity: &Quantity| {
        quantity.unit.is_some() || quantity.currency.is_some() || !quantity.magnitude.is_empty()
    };
    found.iter().any(marked) || UNIT_WORDS.iter().any(|word| starts_with_word(after, word))
}

/// Whether `before` ends with a value word, with or without a following `了`.
fn ends_with_value_word(before: &[char]) -> bool {
    let before = before.strip_suffix(&['了']).unwrap_or(before);
    VALUE_WORDS.iter().any(|word| {
        word.chars()
            .rev()
            .eq(before.iter().rev().copied().take(word.chars().count()))
    })
}

/// Whether the hyphen that starts `text` links a number to the name before it, as in `歼-20`.
fn joins_name(before: &[char], text: &[char]) -> bool {
    text.first().is_some_and(|&c| is_minus(c))
        && before.last().is_some_and(|c| c.is_alphabetic())
        && !ends_with_value_word(before)
        && chain(text, true).is_some_and(|(found, after)| !is_measured(&found, after))
}

/// Keeps the hyphen of a name and reads the numbers after it without a sign or a range word.
fn speak_name(chars: &[char], at: usize, spoken: &mut String) -> Option<usize> {
    let (before, rest) = chars.split_at(at);
    if !joins_name(before, rest) {
        return None;
    }
    let (&hyphen, numbers) = rest.split_first()?;
    let (found, after) = chain(numbers, true)?;
    spoken.push(hyphen);
    spoken.push_str(&hyphenated(&found));
    Some(chars.len() - after.len())
}

/// Appends the reading of what starts at `at`, and returns where the next reading starts.
fn speak(chars: &[char], at: usize, spoken: &mut String) -> usize {
    if let Some(next) = speak_name(chars, at, spoken) {
        return next;
    }
    let (before, rest) = chars.split_at(at);
    let can_group = !matches!(before, [.., d, ','] if d.is_ascii_digit());
    if let Some((found, after)) = chain(rest, can_group) {
        spoken.push_str(&without_repeated_currency(found, after));
        return chars.len() - after.len();
    }
    if let Some(&c) = rest.first() {
        match currency_word(c) {
            Some(word) => spoken.push_str(word),
            None => spoken.push(c),
        }
    }
    at + 1
}

/// Spells every number in `text`, with its sign, unit and currency, in Chinese characters.
// RULE-010, RULE-068, RULE-069, RULE-070, RULE-238
pub fn normalize_numbers(text: &str) -> String {
    let chars = fold_width(text);
    let mut spoken = String::new();
    let mut at = 0;
    while at < chars.len() {
        at = speak(&chars, at, &mut spoken);
    }
    spoken
}
