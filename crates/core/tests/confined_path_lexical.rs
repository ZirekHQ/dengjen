//! Pins RULE-089 (path confinement, P0), lexical part only.
//! The base directory never exists here, so symlink resolution cannot change any outcome.
use dengjen_core::resolve_within;
use proptest::prelude::*;
use std::path::{Path, PathBuf};

const MISSING_BASE: &str = "/dengjen-core-test-missing-base/v";

fn base() -> &'static Path {
    Path::new(MISSING_BASE)
}

#[test]
fn rule089_nested_relative_paths_resolve_under_the_base_directory() {
    let resolved = resolve_within(Path::new("/voices/a"), "onnx/model.onnx");
    assert_eq!(resolved.unwrap(), Path::new("/voices/a/onnx/model.onnx"));
}

#[test]
fn rule089_single_file_name_resolves_to_base_join() {
    assert_eq!(
        resolve_within(base(), "model.onnx").unwrap(),
        base().join("model.onnx")
    );
}

#[test]
fn rule089_current_directory_components_are_allowed_and_kept_unresolved() {
    assert_eq!(
        resolve_within(base(), "./model.onnx").unwrap(),
        base().join("./model.onnx")
    );
    assert_eq!(
        resolve_within(base(), "a/./b.bin").unwrap(),
        base().join("a/./b.bin")
    );
}

#[test]
fn rule089_dot_alone_is_accepted() {
    assert_eq!(resolve_within(base(), ".").unwrap(), base().join("."));
}

#[test]
fn rule089_parent_dir_is_rejected() {
    for value in [
        "../model.onnx",
        "a/../../model.onnx",
        "..",
        "a/..",
        "a/b/../c",
    ] {
        let error = resolve_within(base(), value).unwrap_err();
        assert_eq!(error.relative(), value);
    }
}

#[test]
fn rule089_dot_dot_inside_a_name_is_not_a_parent_component() {
    for value in ["...", "a..b", "..a", "a../b"] {
        assert_eq!(
            resolve_within(base(), value).unwrap(),
            base().join(value),
            "{value}"
        );
    }
}

#[test]
fn rule089_empty_path_is_rejected() {
    let error = resolve_within(base(), "").unwrap_err();
    assert_eq!(error.relative(), "");
}

#[test]
fn rule089_absolute_path_is_rejected() {
    let error = resolve_within(base(), "/etc/passwd").unwrap_err();
    assert_eq!(error.relative(), "/etc/passwd");
}

#[test]
fn rule089_error_display_text_is_exact() {
    let error = resolve_within(base(), "../x").unwrap_err();
    assert_eq!(
        error.to_string(),
        "`../x` must be a relative path inside its base directory"
    );
    let empty = resolve_within(base(), "").unwrap_err();
    assert_eq!(
        empty.to_string(),
        "`` must be a relative path inside its base directory"
    );
}

#[cfg(unix)]
#[test]
fn rule089_unix_double_slash_and_backslash_forms() {
    assert!(resolve_within(base(), "//x").is_err());
    assert_eq!(resolve_within(base(), "a//b").unwrap(), base().join("a//b"));
    // A backslash is an ordinary file-name character on Unix.
    assert_eq!(
        resolve_within(base(), "..\\x").unwrap(),
        base().join("..\\x")
    );
    assert_eq!(
        resolve_within(base(), "C:\\x").unwrap(),
        base().join("C:\\x")
    );
}

#[cfg(windows)]
#[test]
fn rule089_windows_drive_prefix_and_rooted_forms_are_rejected() {
    for value in ["C:\\x", "C:x", "\\x", "\\\\server\\share\\x", "..\\x"] {
        assert!(resolve_within(base(), value).is_err(), "{value}");
    }
}

proptest! {
    #[test]
    fn rule089_normal_components_resolve_to_base_join(
        parts in proptest::collection::vec("[a-zA-Z0-9_]{1,8}", 1..6)
    ) {
        let relative = parts.join("/");
        let expected: PathBuf = base().join(&relative);
        prop_assert_eq!(resolve_within(base(), &relative).unwrap(), expected);
    }

    #[test]
    fn rule089_any_parent_component_is_rejected(
        mut parts in proptest::collection::vec("[a-zA-Z0-9_]{1,8}", 0..5),
        at in 0usize..6
    ) {
        let index = at.min(parts.len());
        parts.insert(index, "..".to_owned());
        let relative = parts.join("/");
        let error = resolve_within(base(), &relative).unwrap_err();
        prop_assert_eq!(error.relative(), relative.as_str());
    }
}
