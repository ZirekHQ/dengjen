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
fn share(from: &mut Quantity, to: &mut Quantity, after: &[char]) {
    let from_takes_percent = from.currency.is_none() && from.magnitude.is_empty();
    if from.unit.is_none() && from_takes_percent && to.unit == Some(Unit::Percent) {
        from.unit = to.unit;
    }
    let takes_percent =
        to.currency.is_none() && to.magnitude.is_empty() && !names_what_was_counted(after);
    if to.unit.is_none() && from.unit == Some(Unit::Percent) && takes_percent {
        to.unit = from.unit;
    }
    if to.currency.is_none() && to.unit != Some(Unit::Percent) && !to.year {
        to.currency = from.currency.take();
    }
    from.year |= to.year && from.could_be_year();
}

/// Whether `after` starts with a year word, a unit word or a currency sign that closes the number,
/// so the number before it is no percentage.
fn names_what_was_counted(after: &[char]) -> bool {
    starts_with_word(after, "年")
        || starts_with_unit_word(after)
        || starts_with_currency_sign(after)
}

fn range(mut from: Quantity, mut to: Quantity, after: &[char]) -> String {
    let cold = from
        .unit
        .or(to.unit)
        .is_some_and(|unit| unit == Unit::Celsius);
    share(&mut from, &mut to, after);
    format!("{}到{}", from.spoken(cold), to.spoken(cold))
}

fn hyphenated(chain: &[Quantity]) -> String {
    let spoken: Vec<String> = chain.iter().map(Quantity::alone).collect();
    spoken.join("-")
}

/// Whether the chain is an area code of three or more digits that starts with zero, followed by
/// one number. Neither part has a unit, currency, fraction, magnitude or sign, and `after` starts
/// with no unit word or closing currency sign.
fn is_phone_number(chain: &[Quantity], after: &[char]) -> bool {
    if starts_with_unit_word(after) || starts_with_currency_sign(after) {
        return false;
    }
    let bare = |quantity: &Quantity| {
        quantity.unit.is_none()
            && quantity.currency.is_none()
            && quantity.fraction.is_empty()
            && quantity.magnitude.is_empty()
            && !quantity.negative
    };
    matches!(chain, [code, number]
        if code.integer.len() >= 3 && code.integer.starts_with('0') && bare(code) && bare(number))
}

fn digit_by_digit(chain: &[Quantity]) -> String {
    let spoken: Vec<String> = chain
        .iter()
        .map(|quantity| words::digits(&quantity.integer))
        .collect();
    spoken.join("-")
}

/// Two hyphenated quantities are a range; a phone number or a longer chain, such as a date, is not.
fn spoken_chain(mut chain: Vec<Quantity>, after: &[char]) -> String {
    if is_phone_number(&chain, after) {
        return digit_by_digit(&chain);
    }
    if chain.len() == 2 {
        if let (Some(to), Some(from)) = (chain.pop(), chain.pop()) {
            return range(from, to, after);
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
    let other_word = WORDS_STARTING_WITH_YUAN
        .iter()
        .any(|word| starts_with_word(after, word));
    let written =
        closing_currency(&found).filter(|word| !other_word && starts_with_word(after, word));
    let mut spoken = spoken_chain(found, after);
    if let Some(kept) = written.and_then(|word| spoken.strip_suffix(word)) {
        spoken.truncate(kept.len());
    }
    spoken
}

/// Words after which a hyphenated number is a value, not the number in a name.
const VALUE_WORDS: [&str; 10] = [
    "气温", "温度", "为", "是", "到", "至", "约", "从", "零下", "亏损",
];

/// Names that end in a word of `VALUE_WORDS`, which then marks no value, as `华为` ends in `为`.
const NAMES_ENDING_IN_VALUE_WORD: [&str; 1] = ["华为"];

/// Units written as words, which make the number before them a value.
const UNIT_WORDS: [&str; 6] = ["度", "元", "美元", "欧元", "英镑", "摄氏度"];

/// Words that start with `元` without naming the currency.
const WORDS_STARTING_WITH_YUAN: [&str; 11] = [
    "元旦",
    "元宵",
    "元月",
    "元素",
    "元件",
    "元器件",
    "元气",
    "元老",
    "元首",
    "元宝",
    "元年",
];

/// The longest word, in characters, that both ends of a range can repeat. A longer word, such as
/// `平方公里`, does not make a range.
const LONGEST_MEASURE: usize = 3;

fn is_measured(found: &[Quantity], after: &[char]) -> bool {
    let marked = |quantity: &Quantity| {
        quantity.unit.is_some() || quantity.currency.is_some() || !quantity.magnitude.is_empty()
    };
    found.iter().any(marked) || starts_with_unit_word(after) || starts_with_currency_sign(after)
}

/// Whether `after` starts with a string of `UNIT_WORDS`, unless it starts with a string of
/// `WORDS_STARTING_WITH_YUAN`.
fn starts_with_unit_word(after: &[char]) -> bool {
    UNIT_WORDS.iter().any(|word| starts_with_word(after, word))
        && !WORDS_STARTING_WITH_YUAN
            .iter()
            .any(|word| starts_with_word(after, word))
}

/// Whether `after` starts with a currency sign that closes the number before it, as in `5€` or
/// `5€-10€`. A sign before a digit opens the next number, as in `15 ¥5999`, and so does a sign
/// after a space that starts a signed number, as in `52 $-100`. Spaces are skipped.
fn starts_with_currency_sign(after: &[char]) -> bool {
    let start = after.iter().position(|&c| c != ' ').unwrap_or(after.len());
    let sign = after.get(start..).unwrap_or_default();
    match sign.split_first() {
        Some((&c, rest)) if currency_word(c).is_some() => {
            !digit_follows(rest) && (start == 0 || quantity(sign, true).is_none())
        }
        _ => false,
    }
}

/// Whether the first character of `text` that is not a space is a digit.
fn digit_follows(text: &[char]) -> bool {
    text.iter()
        .find(|&&c| c != ' ')
        .is_some_and(char::is_ascii_digit)
}

/// Whether `word` can follow both ends of a range: a currency sign or a word of letters.
fn is_measure(word: &[char]) -> bool {
    matches!(word, [sign] if currency_word(*sign).is_some())
        || word.iter().all(|c| c.is_alphabetic())
}

/// Whether `before` ends with a value word, with or without a following `了`.
fn ends_with_value_word(before: &[char]) -> bool {
    let before = before.strip_suffix(&['了']).unwrap_or(before);
    let ends_with = |word: &&str| {
        word.chars()
            .rev()
            .eq(before.iter().rev().copied().take(word.chars().count()))
    };
    VALUE_WORDS.iter().any(ends_with) && !NAMES_ENDING_IN_VALUE_WORD.iter().any(ends_with)
}

/// Whether `before` ends with `word` after a number written in digits, or ending in `百`, `千`,
/// `万` or `亿`.
fn counts(before: &[char], word: &[char]) -> bool {
    before
        .strip_suffix(word)
        .and_then(<[char]>::last)
        .is_some_and(|&c| c.is_ascii_digit() || matches!(c, '百' | '千' | '万' | '亿'))
}

/// Whether the hyphen that starts `text` joins two numbers followed by the same word, as in
/// `20度-30度`, or joins a number that [`counts`] a currency sign to a second number that opens
/// with the same sign, as in `5€-€10`.
fn links_measures(before: &[char], text: &[char]) -> bool {
    let Some((_, numbers)) = text.split_first().filter(|(&c, _)| is_minus(c)) else {
        return false;
    };
    let Some((to, after)) = quantity(numbers, true) else {
        return false;
    };
    let repeats_sign = before.last().is_some_and(|&c| {
        currency_word(c).is_some() && currency_word(c) == to.currency && counts(before, &[c])
    });
    repeats_sign
        || (1..=LONGEST_MEASURE)
            .filter_map(|length| after.get(..length))
            .any(|word| is_measure(word) && counts(before, word))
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

/// Reads a currency sign that closes the first end of a range, as in `5€-10€`, as its currency
/// word followed by `到`.
fn speak_closing_sign(chars: &[char], at: usize, spoken: &mut String) -> Option<usize> {
    let word = currency_word(*chars.get(at)?)?;
    let (before, rest) = chars.split_at(at + 1);
    links_measures(before, rest).then(|| {
        spoken.push_str(word);
        spoken.push('到');
        at + 2
    })
}

/// Appends the reading of what starts at `at`, and returns where the next reading starts.
fn speak(chars: &[char], at: usize, spoken: &mut String) -> usize {
    let (before, rest) = chars.split_at(at);
    if links_measures(before, rest) {
        spoken.push('到');
        return at + 1;
    }
    if let Some(next) = speak_closing_sign(chars, at, spoken) {
        return next;
    }
    if let Some(next) = speak_name(chars, at, spoken) {
        return next;
    }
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
