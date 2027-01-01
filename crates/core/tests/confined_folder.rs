//! Pins SEC-005 for `ConfinedFolder`: every read starts at the root again, so a folder swapped for
//! a link out of the root after the checks gives no bytes.
use dengjen_core::{ConfinedFolder, ConfinedReadError};
use std::fs;
use std::io;
use std::path::Path;

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn assert_escapes(read: Result<Vec<u8>, ConfinedReadError>) {
    assert!(
        matches!(&read, Err(ConfinedReadError::Escapes(_))),
        "{read:?}"
    );
}

#[test]
fn reads_a_file_below_nested_folders() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("voice/g2pw/table.txt"), "table");
    write(&root.path().join("voice/voice.json"), "config");

    let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();
    let pinyin = voice.subfolder("g2pw").unwrap();

    assert_eq!(voice.read("voice.json").unwrap(), b"config");
    assert_eq!(voice.read("g2pw/table.txt").unwrap(), b"table");
    assert_eq!(pinyin.read("table.txt").unwrap(), b"table");
    assert_eq!(pinyin.path(), root.path().join("voice").join("g2pw"));
}

#[test]
fn a_prefix_read_returns_at_most_the_limit() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("voice/voice.json"), "config");
    let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();

    assert_eq!(voice.read_prefix("voice.json", 4).unwrap(), b"conf");
}

#[test]
fn the_current_folder_is_a_subfolder() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("table.txt"), "table");

    let same = ConfinedFolder::new(root.path()).subfolder(".").unwrap();

    assert_eq!(same.read("table.txt").unwrap(), b"table");
}

#[test]
fn a_subfolder_path_that_leaves_the_folder_is_refused() {
    let root = ConfinedFolder::new("voices");

    for relative in ["", "..", "a/../b", "/etc"] {
        let error = root.subfolder(relative).unwrap_err();
        assert_eq!(error.relative(), relative);
    }
}

#[test]
fn a_missing_subfolder_is_an_io_error_that_names_the_file() {
    let root = tempfile::tempdir().unwrap();
    let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();

    match voice.read("model.onnx").unwrap_err() {
        ConfinedReadError::Io { path, source } => {
            assert_eq!(path, root.path().join("voice").join("model.onnx"));
            assert_eq!(source.kind(), io::ErrorKind::NotFound);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_in_the_place_of_a_subfolder_is_an_io_error() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("voice"), "a file");
    let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();

    let read = voice.read("model.onnx");

    assert!(
        matches!(&read, Err(ConfinedReadError::Io { .. })),
        "{read:?}"
    );
}

#[cfg(any(unix, windows))]
mod links {
    use super::*;

    #[cfg(unix)]
    fn link_folder(target: &Path, link: &Path) {
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    /// A junction, which needs no privilege, unlike a symlink.
    #[cfg(windows)]
    fn link_folder(target: &Path, link: &Path) {
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn a_folder_swapped_for_a_link_out_of_the_root_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&root.path().join("voice/model.onnx"), "inside");
        write(&outside.path().join("model.onnx"), "outside");
        let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();
        assert_eq!(voice.read("model.onnx").unwrap(), b"inside");

        fs::remove_dir_all(root.path().join("voice")).unwrap();
        link_folder(outside.path(), &root.path().join("voice"));

        assert_escapes(voice.read("model.onnx"));
    }

    #[test]
    fn a_nested_folder_swapped_for_a_link_out_of_its_parent_is_refused() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("voice/voice.json"), "config");
        write(&root.path().join("other/table.txt"), "other voice");
        link_folder(
            &root.path().join("other"),
            &root.path().join("voice").join("g2pw"),
        );

        let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();
        let pinyin = voice.subfolder("g2pw").unwrap();

        assert_escapes(pinyin.read("table.txt"));
    }

    #[test]
    fn a_folder_link_that_stays_inside_the_root_is_followed() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("real/model.onnx"), "inside");
        link_folder(&root.path().join("real"), &root.path().join("voice"));

        let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();

        assert_eq!(voice.read("model.onnx").unwrap(), b"inside");
    }

    #[test]
    fn a_link_out_of_the_last_folder_is_refused_inside_the_root() {
        let root = tempfile::tempdir().unwrap();
        write(&root.path().join("other/model.onnx"), "other voice");
        fs::create_dir(root.path().join("voice")).unwrap();
        link_folder(
            &root.path().join("other"),
            &root.path().join("voice").join("link"),
        );

        let voice = ConfinedFolder::new(root.path()).subfolder("voice").unwrap();

        assert_escapes(voice.read("link/model.onnx"));
    }
}
