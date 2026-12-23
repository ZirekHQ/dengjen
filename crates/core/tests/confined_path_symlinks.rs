//! Pins RULE-089 with symlink-aware confinement (SEC-005).
use dengjen_core::{resolve_within, PathEscapesBase, ResolveWithinError};
use std::error::Error;
use std::fs;
use std::path::Path;

const MISSING_BASE: &str = "/dengjen-core-test-missing-base/v";

fn escape(base: &Path, value: &str) -> PathEscapesBase {
    match resolve_within(base, value).unwrap_err() {
        ResolveWithinError::Escapes(escape) => escape,
        other => panic!("{value}: expected Escapes, got {other:?}"),
    }
}

#[test]
fn rule089_sec005_lexical_rejection_is_an_escape_with_value_semantics() {
    let a = escape(Path::new(MISSING_BASE), "..");
    let b = escape(Path::new("/other"), "..");
    let c = escape(Path::new(MISSING_BASE), "../y");
    assert_eq!(a, b);
    assert_eq!(a, a.clone());
    assert_ne!(a, c);
    assert!(a.source().is_none());
    let wrapped = ResolveWithinError::Escapes(a.clone());
    assert!(wrapped.source().is_none());
    assert_eq!(wrapped.to_string(), a.to_string());
    assert_eq!(wrapped.relative(), "..");
}

#[test]
fn rule089_sec005_missing_path_still_passes_when_nothing_exists() {
    let resolved = resolve_within(Path::new("/voices/a"), "onnx/model.onnx");
    assert_eq!(resolved.unwrap(), Path::new("/voices/a/onnx/model.onnx"));
}

#[test]
fn rule089_sec005_existing_base_with_missing_tail_passes() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("voice");
    fs::create_dir(&base).unwrap();
    assert_eq!(
        resolve_within(&base, "onnx/model.onnx").unwrap(),
        base.join("onnx/model.onnx")
    );
}

#[test]
fn rule089_sec005_existing_regular_file_passes() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("voice");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("model.onnx"), b"x").unwrap();
    assert_eq!(
        resolve_within(&base, "./model.onnx").unwrap(),
        base.join("./model.onnx")
    );
}

#[test]
fn rule089_sec005_lexical_checks_still_apply_on_an_existing_base() {
    let tmp = tempfile::tempdir().unwrap();
    for value in ["", "..", "a/../b", "/etc/passwd"] {
        let error = resolve_within(tmp.path(), value).unwrap_err();
        assert_eq!(error.relative(), value);
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    struct Fixture {
        _tmp: tempfile::TempDir,
        root: std::path::PathBuf,
        base: std::path::PathBuf,
        outside: std::path::PathBuf,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let base = root.join("base");
        let outside = root.join("outside");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("secret.txt"), b"secret").unwrap();
        Fixture {
            _tmp: tmp,
            root,
            base,
            outside,
        }
    }

    #[test]
    fn rule089_sec005_symlink_dir_pointing_outside_is_rejected() {
        let f = fixture();
        symlink(&f.outside, f.base.join("link")).unwrap();
        for value in ["link/secret.txt", "link/missing.txt", "link"] {
            let error = resolve_within(&f.base, value).unwrap_err();
            assert_eq!(error.relative(), value);
        }
    }

    #[test]
    fn rule089_sec005_symlink_file_pointing_outside_is_rejected() {
        let f = fixture();
        symlink(f.outside.join("secret.txt"), f.base.join("model.onnx")).unwrap();
        let error = resolve_within(&f.base, "model.onnx").unwrap_err();
        assert_eq!(error.relative(), "model.onnx");
    }

    #[test]
    fn rule089_sec005_symlink_chain_ending_outside_is_rejected() {
        let f = fixture();
        symlink(&f.outside, f.base.join("b")).unwrap();
        symlink(f.base.join("b"), f.base.join("a")).unwrap();
        assert!(resolve_within(&f.base, "a/secret.txt").is_err());
    }

    #[test]
    fn rule089_sec005_symlink_to_sibling_with_shared_name_prefix_is_rejected() {
        let f = fixture();
        let evil = f.root.join("base-evil");
        fs::create_dir(&evil).unwrap();
        symlink(&evil, f.base.join("link")).unwrap();
        assert!(resolve_within(&f.base, "link/x").is_err());
    }

    #[test]
    fn rule089_sec005_symlink_inside_base_pointing_inside_base_passes_unresolved() {
        let f = fixture();
        fs::create_dir(f.base.join("real")).unwrap();
        symlink(f.base.join("real"), f.base.join("alias")).unwrap();
        assert_eq!(
            resolve_within(&f.base, "alias/x.txt").unwrap(),
            f.base.join("alias/x.txt")
        );
    }

    #[test]
    fn rule089_sec005_relative_symlink_inside_base_passes() {
        let f = fixture();
        fs::create_dir(f.base.join("real")).unwrap();
        fs::write(f.base.join("real/m.onnx"), b"x").unwrap();
        symlink("real", f.base.join("alias")).unwrap();
        assert_eq!(
            resolve_within(&f.base, "alias/m.onnx").unwrap(),
            f.base.join("alias/m.onnx")
        );
    }

    #[test]
    fn rule089_sec005_base_that_is_itself_a_symlink_passes() {
        let f = fixture();
        let link_base = f.root.join("base-link");
        symlink(&f.base, &link_base).unwrap();
        fs::write(f.base.join("a.txt"), b"x").unwrap();
        assert_eq!(
            resolve_within(&link_base, "a.txt").unwrap(),
            link_base.join("a.txt")
        );
        assert_eq!(
            resolve_within(&link_base, "missing/b.txt").unwrap(),
            link_base.join("missing/b.txt")
        );
    }

    #[test]
    fn rule089_sec005_symlink_in_a_symlinked_base_pointing_outside_is_rejected() {
        let f = fixture();
        let link_base = f.root.join("base-link");
        symlink(&f.base, &link_base).unwrap();
        symlink(&f.outside, f.base.join("link")).unwrap();
        assert!(resolve_within(&link_base, "link/secret.txt").is_err());
    }

    #[test]
    fn rule089_sec005_dangling_symlink_pointing_outside_is_rejected() {
        let f = fixture();
        symlink(f.outside.join("later.onnx"), f.base.join("model.onnx")).unwrap();
        symlink("../outside/later-dir/x", f.base.join("relative.onnx")).unwrap();
        for value in ["model.onnx", "relative.onnx"] {
            let error = resolve_within(&f.base, value).unwrap_err();
            assert_eq!(error.relative(), value);
        }
    }

    #[test]
    fn rule089_sec005_dangling_symlink_named_as_a_directory_is_still_followed() {
        let f = fixture();
        symlink(f.outside.join("later"), f.base.join("out")).unwrap();
        symlink("out/", f.base.join("chain")).unwrap();
        symlink("later", f.base.join("in")).unwrap();
        for value in ["out/", "out/.", "out//", "chain", "chain/"] {
            assert_eq!(escape(&f.base, value).relative(), value);
        }
        for value in ["in/", "in/.", "missing/"] {
            assert_eq!(resolve_within(&f.base, value).unwrap(), f.base.join(value));
        }
    }

    #[test]
    fn rule089_sec005_dangling_symlink_pointing_inside_passes_unresolved() {
        let f = fixture();
        symlink(f.base.join("later.onnx"), f.base.join("model.onnx")).unwrap();
        symlink("sub/later.onnx", f.base.join("relative.onnx")).unwrap();
        for value in ["model.onnx", "relative.onnx"] {
            assert_eq!(resolve_within(&f.base, value).unwrap(), f.base.join(value));
        }
    }

    #[test]
    fn rule089_sec005_symlink_loop_is_rejected() {
        let f = fixture();
        symlink(f.base.join("b"), f.base.join("a")).unwrap();
        symlink(f.base.join("a"), f.base.join("b")).unwrap();
        let error = resolve_within(&f.base, "a").unwrap_err();
        assert_eq!(error.relative(), "a");
    }

    #[test]
    fn rule089_sec005_unreadable_path_part_is_rejected() {
        let f = fixture();
        let locked = f.base.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let probe = fs::read_dir(&locked).is_ok();
        let result = resolve_within(&f.base, "locked/inner/x");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if probe {
            eprintln!("skipped: this process can read a mode-000 directory (running as root?)");
            return;
        }
        let error = result.unwrap_err();
        assert_eq!(error.relative(), "locked/inner/x");
    }

    #[test]
    fn rule089_sec005_path_continuing_past_a_regular_file_is_rejected() {
        let f = fixture();
        fs::write(f.base.join("model.onnx"), b"m").unwrap();
        let error = resolve_within(&f.base, "model.onnx/after-file").unwrap_err();
        assert_eq!(error.relative(), "model.onnx/after-file");
    }

    fn assert_unresolvable(base: &Path, value: &str) {
        assert_unresolvable_error(resolve_within(base, value).unwrap_err(), value);
    }

    fn assert_unresolvable_error(error: ResolveWithinError, value: &str) {
        assert!(
            matches!(&error, ResolveWithinError::Unresolvable { relative, .. } if relative == value),
            "{value}: expected Unresolvable, got {error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!("`{value}` cannot be resolved inside its base directory")
        );
        assert!(error.source().is_some(), "{value}: no source");
    }

    #[test]
    fn rule089_sec005_link_outside_is_an_escape_not_an_unresolvable_path() {
        let f = fixture();
        symlink(&f.outside, f.base.join("link")).unwrap();
        symlink(f.outside.join("later.onnx"), f.base.join("dangling.onnx")).unwrap();
        for value in ["link/secret.txt", "dangling.onnx"] {
            assert_eq!(escape(&f.base, value).relative(), value);
        }
    }

    #[test]
    fn rule089_sec005_loop_and_path_past_a_file_are_unresolvable() {
        let f = fixture();
        symlink(f.base.join("b"), f.base.join("a")).unwrap();
        symlink(f.base.join("a"), f.base.join("b")).unwrap();
        fs::write(f.base.join("model.onnx"), b"m").unwrap();
        assert_unresolvable(&f.base, "a");
        assert_unresolvable(&f.base, "model.onnx/after-file");
    }

    #[test]
    fn rule089_sec005_unreadable_path_part_is_unresolvable() {
        let f = fixture();
        let locked = f.base.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let probe = fs::read_dir(&locked).is_ok();
        let result = resolve_within(&f.base, "locked/inner/x");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if probe {
            eprintln!("skipped: this process can read a mode-000 directory (running as root?)");
            return;
        }
        assert_unresolvable_error(result.unwrap_err(), "locked/inner/x");
    }
}
