//! Escaping of untrusted text before it reaches the log of Speech Dispatcher.

/// `text` with control and non-printable characters escaped, so a voice config cannot forge or
/// hide log lines.
pub fn escaped(text: &str) -> String {
    text.escape_debug().to_string()
}
