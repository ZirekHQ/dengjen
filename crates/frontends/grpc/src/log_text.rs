//! Escaping for client-supplied text that reaches the server log.

use std::fmt::{self, Display};
use tracing_subscriber::field::RecordFields;
use tracing_subscriber::fmt::format::{DefaultFields, Writer};
use tracing_subscriber::fmt::FormatFields;

/// Renders `text` with control and non-printable characters escaped, so a client cannot forge or
/// hide log lines.
pub(crate) fn escaped(text: impl Display) -> String {
    text.to_string().escape_debug().to_string()
}

/// Log fields in the default format, without colours and passed through [`on_one_line`]. It covers
/// the events of the engine crates, whose text does not go through [`escaped`].
pub(crate) struct EscapedFields;

impl<'writer> FormatFields<'writer> for EscapedFields {
    fn format_fields<R: RecordFields>(
        &self,
        mut writer: Writer<'writer>,
        fields: R,
    ) -> fmt::Result {
        let mut text = String::new();
        DefaultFields::new().format_fields(Writer::new(&mut text), fields)?;
        writer.write_str(&on_one_line(&text))
    }
}

/// `text` with the characters that can forge or hide log text escaped. Unlike [`escaped`], it keeps
/// quotes and backslashes, so text that is already escaped does not change.
fn on_one_line(text: &str) -> String {
    text.chars()
        .map(|c| match forges_log_text(c) {
            true => c.escape_default().to_string(),
            false => c.to_string(),
        })
        .collect()
}

/// Control characters, bidirectional controls and common zero-width characters. Other blank
/// characters, such as U+3164, are not covered. The joiners U+200C and U+200D are left out because
/// Persian, Kurdish and Indic spelling needs them.
fn forges_log_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        )
        || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        || matches!(c, '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::{escaped, on_one_line};

    #[test]
    fn line_breaks_and_terminal_escapes_are_escaped() {
        let forged = "a\n[INFO] forged\r\u{1b}[2J\u{85}\u{2028}end";
        assert_eq!(
            escaped(forged),
            r"a\n[INFO] forged\r\u{1b}[2J\u{85}\u{2028}end"
        );
    }

    #[test]
    fn ordinary_text_and_non_ascii_letters_stay_readable() {
        let path = "/voices/tugão-medium.json";
        assert_eq!(escaped(path), path);
    }

    #[test]
    fn log_fields_escape_control_and_invisible_characters() {
        assert_eq!(
            on_one_line("a\n\u{1b}[2J\u{ad}\u{200b}\u{202e}\u{feff}\u{e0041}b"),
            r"a\n\u{1b}[2J\u{ad}\u{200b}\u{202e}\u{feff}\u{e0041}b"
        );
    }

    #[test]
    fn log_fields_keep_escaped_text_quotes_and_joiners() {
        let text = "failed for `C:\\voices\\a\\n.json`: \"می\u{200c}خواهم\"";
        assert_eq!(on_one_line(text), text);
    }
}
