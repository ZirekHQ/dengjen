// Opening a file and reading the clipboard: what the window does with the text.
use std::path::{Path, PathBuf};

use dengjen_gtk::source::{from_clipboard, from_file, Change};
use tempfile::TempDir;

const NO_TEXT: &str = "The clipboard has no text.";

fn write(folder: &TempDir, name: &str, contents: &[u8]) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::write(&path, contents).expect("the temporary folder is writable");
    path
}

fn opened(name: &str, contents: &[u8]) -> Change {
    let folder = TempDir::new().expect("a temporary folder");
    from_file(&write(&folder, name, contents))
}

fn show(text: &str) -> Change {
    Change::Show(text.to_owned())
}

fn toast(message: &str) -> Change {
    Change::Toast(message.to_owned())
}

fn could_not_open(path: &Path, error: &str) -> Change {
    toast(&format!("Could not open {}: {error}", path.display()))
}

#[test]
fn rule264_a_markdown_file_shows_its_text_without_reading_it() {
    assert_eq!(
        opened("notes.md", "# Silav\n\n**Dinya** xweş e.".as_bytes()),
        show("Silav\n\nDinya xweş e.")
    );
}

#[test]
fn rule264_the_extension_counts_in_any_case() {
    assert_eq!(opened("NOTES.MD", b"# Silav"), show("Silav"));
}

#[test]
fn rule264_an_unknown_extension_is_plain_text() {
    assert_eq!(opened("notes.log", b"# Silav"), show("# Silav"));
}

#[test]
fn rule264_a_missing_extension_is_plain_text() {
    assert_eq!(opened("notes", b"# Silav"), show("# Silav"));
}

#[test]
fn rule264_an_empty_file_shows_an_empty_text() {
    assert_eq!(opened("empty.txt", b""), show(""));
}

#[test]
fn rule264_a_file_that_is_not_text_names_the_path_and_the_error() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = write(&folder, "sound.txt", &[0xC3, 0x28]);
    assert_eq!(
        from_file(&path),
        could_not_open(&path, "the file is not UTF-8 or UTF-16 text")
    );
}

#[test]
fn rule264_a_missing_file_names_the_path_and_the_error() {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("missing.txt");
    let error = std::fs::read(&path).expect_err("the file does not exist");
    assert_eq!(from_file(&path), could_not_open(&path, &error.to_string()));
}

#[test]
fn rule265_clipboard_text_is_shown_and_read_unchanged() {
    assert_eq!(
        from_clipboard(Ok::<_, ()>(Some(" Silav dinya\n".to_owned()))),
        Change::ShowAndRead(" Silav dinya\n".to_owned())
    );
}

#[test]
fn rule265_a_blank_clipboard_only_shows_the_message() {
    ["", "   \n", "\t\u{a0}\r\n"].into_iter().for_each(|blank| {
        assert_eq!(
            from_clipboard(Ok::<_, ()>(Some(blank.to_owned()))),
            toast(NO_TEXT),
            "{blank:?}"
        );
    });
}

#[test]
fn rule265_a_clipboard_without_text_only_shows_the_message() {
    assert_eq!(from_clipboard(Ok::<_, ()>(None)), toast(NO_TEXT));
}

#[test]
fn rule265_a_failed_clipboard_read_only_shows_the_message() {
    assert_eq!(from_clipboard(Err("the read failed")), toast(NO_TEXT));
}
