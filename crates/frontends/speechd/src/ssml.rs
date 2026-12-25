//! Reads the SSML Speech Dispatcher sends: text, and the index marks in it.

/// Tags that keep the words on their two sides apart.
const SEPARATING_TAGS: [&str; 3] = ["s", "p", "break"];

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(String),
    Mark(String),
}

pub(crate) fn is_ssml(text: &str) -> bool {
    text.trim_start().starts_with("<speak")
}

/// Splits SSML into decoded text and marks, in order. An unclosed tag drops the text up to the next `<`.
pub(crate) fn split(ssml: &str) -> Vec<Piece> {
    let mut parts = ssml.split('<');
    let mut text = parts.next().unwrap_or_default().to_owned();
    let mut pieces = Vec::new();
    for (tag, after) in parts.filter_map(split_tag) {
        if let Some(name) = mark_name(tag) {
            pieces.extend(take_text(&mut text));
            pieces.push(Piece::Mark(name.to_owned()));
        } else if separates(tag) {
            text.push(' ');
        }
        text.push_str(after);
    }
    pieces.extend(take_text(&mut text));
    pieces
}

fn take_text(raw: &mut String) -> Option<Piece> {
    let text = decode_entities(&std::mem::take(raw));
    (!text.is_empty()).then_some(Piece::Text(text))
}

/// Splits after the `>` that closes the tag. A `>` inside quotes belongs to an attribute value.
fn split_tag(part: &str) -> Option<(&str, &str)> {
    let mut open_quote = None;
    let close = part.char_indices().find_map(|(index, c)| {
        match (open_quote, c) {
            (None, '>') => return Some(index + 1),
            (None, '"' | '\'') => open_quote = Some(c),
            (Some(quote), _) if quote == c => open_quote = None,
            _ => {}
        }
        None
    })?;
    Some(part.split_at(close))
}

/// The name of a `<mark>`. A name goes out as one reply line, so a control character voids it.
fn mark_name(tag: &str) -> Option<&str> {
    let attributes = tag
        .strip_prefix("mark")
        .filter(|rest| rest.starts_with(char::is_whitespace))?;
    let (_, value) = attributes.split_once("name=")?;
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (name, _) = value.strip_prefix(quote)?.split_once(quote)?;
    (!name.is_empty() && !name.contains(char::is_control)).then_some(name)
}

fn separates(tag: &str) -> bool {
    tag.trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))
        .next()
        .is_some_and(|name| SEPARATING_TAGS.contains(&name))
}

/// Decodes each entity once. Text that is not a known entity stays as it is.
fn decode_entities(text: &str) -> String {
    let mut parts = text.split('&');
    let mut decoded = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let entity = part
            .split_once(';')
            .and_then(|(name, rest)| Some((entity(name)?, rest)));
        let (first, rest) = entity.unwrap_or(('&', part));
        decoded.push(first);
        decoded.push_str(rest);
    }
    decoded
}

fn entity(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => character(name.strip_prefix('#')?),
    }
}

fn character(number: &str) -> Option<char> {
    let code = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    char::from_u32(code.ok()?)
}
