//! Escaping of untrusted text before it reaches the terminal.

use std::fmt;
use tracing_subscriber::field::RecordFields;
use tracing_subscriber::fmt::format::{DefaultFields, Writer};
use tracing_subscriber::fmt::FormatFields;

/// Log fields in the default format, without colours and passed through [`printable`].
pub struct PrintableFields;

impl<'writer> FormatFields<'writer> for PrintableFields {
    fn format_fields<R: RecordFields>(
        &self,
        mut writer: Writer<'writer>,
        fields: R,
    ) -> fmt::Result {
        let mut text = String::new();
        DefaultFields::new().format_fields(Writer::new(&mut text), fields)?;
        writer.write_str(&printable(&text))
    }
}

/// Control characters, bidirectional controls and common zero-width characters. Other blank
/// characters, such as U+3164, are not covered. The joiners U+200C and U+200D are left out because
/// Persian, Kurdish and Indic spelling needs them.
pub fn drives_terminal(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        )
        || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        || matches!(c, '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// `text` with the characters that can drive the terminal escaped.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| match drives_terminal(c) {
            true => c.escape_default().to_string(),
            false => c.to_string(),
        })
        .collect()
}
