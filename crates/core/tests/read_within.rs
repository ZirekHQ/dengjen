//! Pins RULE-089 and SEC-005 for `read_within`, the single-open confined read.
use dengjen_core::{read_prefix_within, read_within, ConfinedReadError};
use std::error::Error;
use std::fs;

fn base_dir() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("base");
    fs::create_dir(&base).unwrap();
    (tmp, base)
}

#[test]
fn rule089_sec005_reads_the_exact_bytes_of_a_file_inside_the_base() {
    let (_tmp, base) = base_dir();
    fs::write(base.join("model.onnx"), b"hello").unwrap();
    assert_eq!(read_within(&base, "model.onnx").unwrap(), b"hello");
}

#[test]
fn rule089_sec005_reads_nested_and_dot_prefixed_paths() {
    let (_tmp, base) = base_dir();
    fs::create_dir(base.join("onnx")).unwrap();
    fs::write(base.join("onnx/m.bin"), [0u8, 255, 1, 254]).unwrap();
    assert_eq!(
        read_within(&base, "onnx/m.bin").unwrap(),
        vec![0, 255, 1, 254]
    );
    assert_eq!(
        read_within(&base, "./onnx/m.bin").unwrap(),
        vec![0, 255, 1, 254]
    );
}

#[test]
fn read_prefix_within_returns_at_most_the_limit() {
    let (_tmp, base) = base_dir();
    fs::write(base.join("model.onnx"), b"hello").unwrap();
    assert_eq!(read_prefix_within(&base, "model.onnx", 3).unwrap(), b"hel");
    assert_eq!(
        read_prefix_within(&base, "model.onnx", 9).unwrap(),
        b"hello"
    );
}

#[test]
fn rule089_sec005_empty_file_returns_empty_vec() {
    let (_tmp, base) = base_dir();
    fs::write(base.join("empty"), b"").unwrap();
    assert_eq!(read_within(&base, "empty").unwrap(), Vec::<u8>::new());
}

#[test]
fn rule089_sec005_large_file_round_trips() {
    let (_tmp, base) = base_dir();
    let data: Vec<u8> = (0..1_048_576u32).map(|i| (i % 251) as u8).collect();
    fs::write(base.join("big.bin"), &data).unwrap();
    assert_eq!(read_within(&base, "big.bin").unwrap(), data);
}

#[test]
fn rule089_sec005_missing_file_is_an_io_not_found_error() {
    let (_tmp, base) = base_dir();
    let error = read_within(&base, "missing.bin").unwrap_err();
    match &error {
        ConfinedReadError::Io { path, source } => {
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
            assert!(path.ends_with("missing.bin"), "path was {path:?}");
        }
        other => panic!("expected Io, got {other:?}"),
    }
    let inner = error.source().expect("Io must expose its source");
    let io = inner.downcast_ref::<std::io::Error>().expect("io::Error");
    assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn rule089_sec005_missing_base_is_an_io_not_found_error() {
    let (_tmp, base) = base_dir();
    let error = read_within(&base.join("nope"), "a.bin").unwrap_err();
    assert!(
        matches!(&error, ConfinedReadError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound),
        "{error:?}"
    );
}

#[test]
fn rule089_sec005_an_empty_base_is_the_current_directory() {
    let expected = fs::read("Cargo.toml").unwrap();
    assert_eq!(read_within("".as_ref(), "Cargo.toml").unwrap(), expected);
}

#[test]
fn rule089_sec005_directory_target_is_an_io_error() {
    let (_tmp, base) = base_dir();
    fs::create_dir(base.join("sub")).unwrap();
    let error = read_within(&base, "sub").unwrap_err();
    assert!(matches!(error, ConfinedReadError::Io { .. }), "{error:?}");
}

#[test]
fn rule089_sec005_lexical_escapes_are_rejected_with_the_relative_text() {
    let (_tmp, base) = base_dir();
    for value in ["", "..", "../x", "a/../../x", "/etc/passwd"] {
        match read_within(&base, value).unwrap_err() {
            ConfinedReadError::Escapes(escape) => assert_eq!(escape.relative(), value),
            other => panic!("{value}: expected Escapes, got {other:?}"),
        }
    }
}

#[test]
fn rule089_sec005_escapes_error_display_names_the_path_and_exposes_its_source() {
    let (_tmp, base) = base_dir();
    let error = read_within(&base, "../x").unwrap_err();
    assert!(error.to_string().contains("../x"), "{error}");
    assert!(error.source().is_some());
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn rule089_sec005_symlink_to_a_file_outside_is_rejected_and_never_read() {
        let (tmp, base) = base_dir();
        fs::write(tmp.path().join("secret.txt"), b"secret").unwrap();
        symlink(tmp.path().join("secret.txt"), base.join("model.onnx")).unwrap();
        match read_within(&base, "model.onnx").unwrap_err() {
            ConfinedReadError::Escapes(escape) => assert_eq!(escape.relative(), "model.onnx"),
            other => panic!("expected Escapes, got {other:?}"),
        }
    }

    #[test]
    fn rule089_sec005_symlinked_directory_outside_is_rejected() {
        let (tmp, base) = base_dir();
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("s.txt"), b"secret").unwrap();
        symlink(&outside, base.join("d")).unwrap();
        assert!(matches!(
            read_within(&base, "d/s.txt").unwrap_err(),
            ConfinedReadError::Escapes(_)
        ));
    }

    #[test]
    fn rule089_sec005_symlink_inside_base_to_inside_base_is_read() {
        let (_tmp, base) = base_dir();
        fs::write(base.join("real.bin"), b"inside").unwrap();
        symlink(base.join("real.bin"), base.join("alias.bin")).unwrap();
        assert_eq!(read_within(&base, "alias.bin").unwrap(), b"inside");
    }

    #[test]
    fn rule089_sec005_symlinked_base_is_read() {
        let (tmp, base) = base_dir();
        fs::write(base.join("a.bin"), b"abc").unwrap();
        let link_base = tmp.path().join("base-link");
        symlink(&base, &link_base).unwrap();
        assert_eq!(read_within(&link_base, "a.bin").unwrap(), b"abc");
    }

    #[test]
    fn rule089_sec005_swapping_a_symlink_during_reads_never_returns_outside_bytes() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;

        let (tmp, base) = base_dir();
        fs::write(base.join("inside.bin"), b"INSIDE").unwrap();
        fs::write(tmp.path().join("outside.bin"), b"OUTSIDE").unwrap();
        let link = base.join("model.bin");
        symlink(base.join("inside.bin"), &link).unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let swaps = Arc::new(AtomicU32::new(0));
        let flipper = {
            let (stop, swaps) = (Arc::clone(&stop), Arc::clone(&swaps));
            let link = link.clone();
            let inside = base.join("inside.bin");
            let outside = tmp.path().join("outside.bin");
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let target = if swaps.load(Ordering::SeqCst).is_multiple_of(2) {
                        &outside
                    } else {
                        &inside
                    };
                    let tmp_link = link.with_extension("swap");
                    symlink(target, &tmp_link).unwrap();
                    fs::rename(&tmp_link, &link).unwrap();
                    swaps.fetch_add(1, Ordering::SeqCst);
                }
            })
        };

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut iterations = 0u32;
        let mut inside_reads = 0u32;
        while (iterations < 3000 || inside_reads == 0 || swaps.load(Ordering::SeqCst) == 0)
            && std::time::Instant::now() < deadline
        {
            if let Ok(bytes) = read_within(&base, "model.bin") {
                assert_eq!(bytes, b"INSIDE", "outside bytes leaked through the race");
                inside_reads += 1;
            }
            iterations += 1;
        }
        stop.store(true, Ordering::SeqCst);
        flipper.join().unwrap();
        assert!(
            swaps.load(Ordering::SeqCst) > 0,
            "the link was never swapped"
        );
        assert!(iterations > 0);
        assert!(
            inside_reads > 0,
            "no read succeeded in {iterations} attempts"
        );
    }
}
