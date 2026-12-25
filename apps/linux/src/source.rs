//! Text for the window from an opened file or the clipboard.

use std::path::Path;

use dengjen_app::import::{self, Format};

/// What the window does after it opened a file or read the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Ends the reading and replaces the text.
    Show(String),
    /// Ends the reading, replaces the text and reads it from the start.
    ShowAndRead(String),
    /// Shows a message and leaves the text and the reading as they are.
    Toast(String),
}

/// The text of the file at `path`. An unknown or missing extension means plain text.
pub fn from_file(path: &Path) -> Change {
    match file_text(path) {
        Ok(text) => Change::Show(text),
        Err(error) => Change::Toast(format!("Could not open {}: {error}", path.display())),
    }
}

/// The text the clipboard gave, unless it is blank, missing or failed to load.
pub fn from_clipboard<E>(text: Result<Option<String>, E>) -> Change {
    match text {
        Ok(Some(text)) if !text.trim().is_empty() => Change::ShowAndRead(text),
        _ => Change::Toast("The clipboard has no text.".to_owned()),
    }
}

fn file_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    import::text_from_bytes(&bytes, format_of(path)).map_err(|error| error.to_string())
}

fn format_of(path: &Path) -> Format {
    path.extension()
        .and_then(|extension| extension.to_str())
        .and_then(Format::from_extension)
        .unwrap_or(Format::PlainText)
}
