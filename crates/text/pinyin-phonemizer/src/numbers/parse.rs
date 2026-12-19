const YEAR_DIGITS: usize = 4;
const GROUP_DIGITS: usize = 3;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Unit {
    Percent,
    Celsius,
}

/// A written number with its sign, currency and unit.
pub(super) struct Quantity {
    pub(super) negative: bool,
    pub(super) currency: Option<&'static str>,
    pub(super) integer: String,
    pub(super) fraction: Vec<String>,
    pub(super) unit: Option<Unit>,
    /// `万`, `亿` and the like, written after the digits and spoken before the currency.
    pub(super) magnitude: String,
    pub(super) year: bool,
    /// Written with comma groups, as in `1,000`.
    pub(super) grouped: bool,
}

fn magnitude(text: &[char]) -> (String, &[char]) {
    let length = text
        .iter()
        .take_while(|&&c| matches!(c, '百' | '千' | '万' | '亿'))
        .count();
    let (found, rest) = text.split_at(length);
    (found.iter().collect(), rest)
}

pub(super) fn is_minus(c: char) -> bool {
    matches!(c, '-' | '\u{2212}')
}

pub(super) fn currency_word(c: char) -> Option<&'static str> {
    match c {
        '¥' | '￥' => Some("元"),
        '$' | '＄' => Some("美元"),
        '€' => Some("欧元"),
        '£' => Some("英镑"),
        _ => None,
    }
}

fn skip_spaces(text: &[char]) -> &[char] {
    let spaces = text.iter().take_while(|&&c| c == ' ').count();
    text.get(spaces..).unwrap_or_default()
}

fn sign(text: &[char]) -> (bool, &[char]) {
    match text.split_first() {
        Some((&c, rest)) if is_minus(c) => (true, rest),
        _ => (false, text),
    }
}

fn currency(text: &[char]) -> (Option<&'static str>, &[char]) {
    match text.split_first() {
        Some((&c, rest)) if currency_word(c).is_some() => (currency_word(c), skip_spaces(rest)),
        _ => (None, text),
    }
}

fn digit_run(text: &[char]) -> Option<(String, &[char])> {
    let length = text.iter().take_while(|c| c.is_ascii_digit()).count();
    let (run, rest) = text.split_at(length);
    (length > 0).then(|| (run.iter().collect(), rest))
}

fn comma_group(text: &[char]) -> Option<(String, &[char])> {
    let (run, rest) = digit_run(text.strip_prefix(&[','])?)?;
    (run.len() == GROUP_DIGITS).then_some((run, rest))
}

/// Joins `1,234,567` into one integer. Returns `None` for any other comma layout.
fn grouped<'a>(head: &str, mut rest: &'a [char]) -> Option<(String, &'a [char])> {
    if head.len() > GROUP_DIGITS || head.starts_with('0') {
        return None;
    }
    let mut joined = head.to_string();
    while let Some((group, after)) = comma_group(rest) {
        joined.push_str(&group);
        rest = after;
    }
    let trailing = matches!(rest, [',', d, ..] if d.is_ascii_digit());
    (joined.len() > head.len() && !trailing).then_some((joined, rest))
}

fn fraction(text: &[char]) -> Option<(String, &[char])> {
    digit_run(text.strip_prefix(&['.'])?)
}

fn unit(text: &[char]) -> Option<(Unit, &[char])> {
    if let Some((&('%' | '％'), rest)) = text.split_first() {
        return Some((Unit::Percent, rest));
    }
    match skip_spaces(text) {
        ['℃', rest @ ..] | ['°', 'C', rest @ ..] => Some((Unit::Celsius, rest)),
        _ => None,
    }
}

/// Whether the digits after a point start a number that carries its own unit.
fn starts_united_value(text: &[char]) -> bool {
    let after_digits = digit_run(text).map_or(text, |(_, rest)| rest);
    let after_value = fraction(after_digits).map_or(after_digits, |(_, rest)| rest);
    unit(after_value).is_some()
}

/// The fraction and unit after an integer. A unit takes at most one fraction.
fn tail(text: &[char]) -> (Vec<String>, Option<Unit>, &[char]) {
    let (first, after) = match fraction(text) {
        Some((digits, rest)) => (Some(digits), rest),
        None => (None, text),
    };
    if let Some((found, rest)) = unit(after) {
        return (first.into_iter().collect(), Some(found), rest);
    }
    let (fractions, rest) = bare_fractions(text);
    (fractions, None, rest)
}

/// Every `.digits` group that does not start a number with its own unit.
fn bare_fractions(mut rest: &[char]) -> (Vec<String>, &[char]) {
    let mut fractions = Vec::new();
    while let Some((digits, after)) = fraction(rest) {
        if starts_united_value(rest.get(1..).unwrap_or_default()) {
            break;
        }
        fractions.push(digits);
        rest = after;
    }
    (fractions, rest)
}

struct Integer {
    digits: String,
    grouped: bool,
}

fn integer(text: &[char], can_group: bool) -> Option<(Integer, &[char])> {
    let (head, rest) = digit_run(text)?;
    let joined = can_group.then(|| grouped(&head, rest)).flatten();
    let is_grouped = joined.is_some();
    let (digits, rest) = joined.unwrap_or((head, rest));
    let found = Integer {
        digits,
        grouped: is_grouped,
    };
    Some((found, rest))
}

fn signed_currency(text: &[char]) -> (bool, Option<&'static str>, &[char]) {
    let (before, text) = sign(text);
    let (word, text) = currency(text);
    let (after, text) = sign(text);
    (before || after, word, text)
}

impl Quantity {
    /// Whether this is a bare number with as many digits as a year.
    pub(super) fn could_be_year(&self) -> bool {
        !self.negative
            && self.currency.is_none()
            && self.unit.is_none()
            && self.fraction.is_empty()
            && self.magnitude.is_empty()
            && !self.grouped
            && self.integer.len() == YEAR_DIGITS
    }
}

/// Reads one quantity from the start of `text`.
// RULE-068, RULE-069, RULE-070
pub(super) fn quantity(text: &[char], can_group: bool) -> Option<(Quantity, &[char])> {
    let (negative, currency, text) = signed_currency(text);
    let (integer, rest) = integer(text, can_group)?;
    let (fraction, unit, rest) = tail(rest);
    let (magnitude, rest) = magnitude(rest);
    let bare = !integer.grouped && fraction.is_empty() && unit.is_none() && magnitude.is_empty();
    let found = Quantity {
        negative,
        currency,
        year: bare && integer.digits.len() == YEAR_DIGITS && rest.first() == Some(&'年'),
        integer: integer.digits,
        fraction,
        unit,
        magnitude,
        grouped: integer.grouped,
    };
    Some((found, rest))
}
