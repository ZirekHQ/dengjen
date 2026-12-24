//! Escaping for client-supplied text that reaches the server log.

use std::fmt::Display;

/// Renders `text` with control and non-printable characters escaped, so a client cannot forge or
/// hide log lines.
pub(crate) fn escaped(text: impl Display) -> String {
    text.to_string().escape_debug().to_string()
}

#[cfg(test)]
mod tests {
    use super::escaped;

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
}
