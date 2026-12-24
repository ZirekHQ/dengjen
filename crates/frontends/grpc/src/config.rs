//! A startup setting the server cannot use.

use std::fmt;

/// An environment value that stops the server from starting; the message names the variable.
#[derive(PartialEq, Eq)]
pub struct ConfigError(String);

impl ConfigError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// `main` returns this error, and Rust prints a returned error with `Debug`.
impl fmt::Debug for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for ConfigError {}

/// The value of `name`, or `None` when it is unset or blank.
pub(crate) fn non_blank(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    lookup(name).filter(|raw| !raw.trim().is_empty())
}

/// Reads `name` from the process environment. A value that is not valid Unicode is read lossily,
/// so it fails parsing instead of passing as unset.
pub(crate) fn env_lookup(name: &str) -> Option<String> {
    std::env::var_os(name).map(|raw| raw.to_string_lossy().into_owned())
}
