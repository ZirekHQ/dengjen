//! Escaping for client-supplied text that reaches the server log.

use std::fmt::Display;

/// Renders `text` with newlines, carriage returns, escape codes, quotes and other control or
/// non-printable characters escaped, so a client cannot forge or hide log lines.
pub(crate) fn escaped(text: impl Display) -> String {
    text.to_string().escape_debug().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_and_terminal_escapes_are_escaped() {
        let forged = "a\n[INFO] forged\r\u{1b}[2J\u{85}\u{2028}end";

        let logged = escaped(forged);

        assert!(!logged.chars().any(char::is_control), "{logged:?}");
        assert!(!logged.contains('\u{2028}'), "{logged:?}");
        assert_eq!(logged, r"a\n[INFO] forged\r\u{1b}[2J\u{85}\u{2028}end");
    }

    #[test]
    fn ordinary_text_and_non_ascii_letters_stay_readable() {
        assert_eq!(
            escaped("/voices/tugão-medium.json"),
            "/voices/tugão-medium.json"
        );
    }

    #[test]
    fn any_display_value_is_accepted() {
        assert_eq!(escaped(42), "42");
    }
}
