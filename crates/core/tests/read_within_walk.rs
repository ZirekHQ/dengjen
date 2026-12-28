#![cfg(unix)]
//! Pins SEC-005 for the component-by-component open of `read_within` on Unix: symlinks are
//! followed only while they stay inside the base, and only regular files are read.
use dengjen_core::{read_within, ConfinedReadError};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

fn base_dir() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("base");
    fs::create_dir(&base).unwrap();
    (tmp, base)
}

fn assert_escapes(base: &Path, relative: &str) {
    match read_within(base, relative).unwrap_err() {
        ConfinedReadError::Escapes(escape) => assert_eq!(escape.relative(), relative),
        other => panic!("{relative}: expected Escapes, got {other:?}"),
    }
}

#[test]
fn sec005_relative_link_with_parent_steps_inside_the_base_is_read() {
    let (_tmp, base) = base_dir();
    fs::create_dir_all(base.join("a/b")).unwrap();
    fs::write(base.join("real.bin"), b"real").unwrap();
    symlink("../../real.bin", base.join("a/b/link.bin")).unwrap();
    assert_eq!(read_within(&base, "a/b/link.bin").unwrap(), b"real");
}

#[test]
fn sec005_relative_link_climbing_above_the_base_is_rejected() {
    let (tmp, base) = base_dir();
    fs::create_dir(base.join("a")).unwrap();
    fs::write(tmp.path().join("secret.bin"), b"secret").unwrap();
    symlink("../../secret.bin", base.join("a/link.bin")).unwrap();
    assert_escapes(&base, "a/link.bin");
}

#[test]
fn sec005_absolute_link_that_re_enters_the_base_through_a_parent_step_is_rejected() {
    let (tmp, base) = base_dir();
    fs::write(tmp.path().join("secret.bin"), b"secret").unwrap();
    symlink(base.join("..").join("secret.bin"), base.join("link.bin")).unwrap();
    assert_escapes(&base, "link.bin");
}

#[test]
fn sec005_chained_links_inside_the_base_are_read() {
    let (_tmp, base) = base_dir();
    fs::create_dir(base.join("real")).unwrap();
    fs::write(base.join("real/m.bin"), b"chained").unwrap();
    symlink(base.join("real"), base.join("dir-link")).unwrap();
    symlink("dir-link/m.bin", base.join("file-link.bin")).unwrap();
    assert_eq!(read_within(&base, "file-link.bin").unwrap(), b"chained");
}

#[test]
fn sec005_an_absolute_link_through_another_alias_of_the_base_is_read() {
    let (tmp, base) = base_dir();
    fs::write(base.join("real.bin"), b"alias").unwrap();
    let alias = tmp.path().join("alias");
    symlink(&base, &alias).unwrap();
    symlink(alias.join("real.bin"), base.join("link.bin")).unwrap();
    assert_eq!(read_within(&base, "link.bin").unwrap(), b"alias");
}

#[test]
fn sec005_a_parent_step_after_another_alias_of_the_base_is_rejected() {
    let (tmp, base) = base_dir();
    fs::write(tmp.path().join("secret.bin"), b"secret").unwrap();
    let alias = tmp.path().join("alias");
    symlink(&base, &alias).unwrap();
    symlink(alias.join("../secret.bin"), base.join("link.bin")).unwrap();
    assert_escapes(&base, "link.bin");
}

#[test]
fn sec005_a_link_that_names_a_file_as_a_directory_is_an_io_error() {
    let (_tmp, base) = base_dir();
    fs::write(base.join("real.bin"), b"real").unwrap();
    let absolute = format!("{}/real.bin/", base.display());
    for target in ["real.bin/", "real.bin/.", absolute.as_str()] {
        let link = base.join("link.bin");
        symlink(target, &link).unwrap();
        let outcome = read_within(&base, "link.bin");
        assert!(
            matches!(outcome, Err(ConfinedReadError::Io { .. })),
            "{target}: {outcome:?}"
        );
        fs::remove_file(link).unwrap();
    }
}

#[test]
fn sec005_a_relative_path_that_names_a_file_as_a_directory_is_an_io_error() {
    let (_tmp, base) = base_dir();
    fs::write(base.join("real.bin"), b"real").unwrap();
    for relative in ["real.bin/", "real.bin/."] {
        let outcome = read_within(&base, relative);
        assert!(
            matches!(outcome, Err(ConfinedReadError::Io { .. })),
            "{relative}: {outcome:?}"
        );
    }
}

#[test]
fn sec005_a_directory_link_with_a_trailing_slash_is_followed() {
    let (_tmp, base) = base_dir();
    fs::create_dir(base.join("real")).unwrap();
    fs::write(base.join("real/m.bin"), b"slash").unwrap();
    symlink("real/", base.join("d")).unwrap();
    assert_eq!(read_within(&base, "d/m.bin").unwrap(), b"slash");
}

#[test]
fn sec005_a_chain_of_forty_links_is_read_and_a_longer_one_is_an_io_error() {
    let (_tmp, base) = base_dir();
    fs::write(base.join("0"), b"chain").unwrap();
    for hop in 1..=41 {
        symlink((hop - 1).to_string(), base.join(hop.to_string())).unwrap();
    }
    assert_eq!(read_within(&base, "40").unwrap(), b"chain");
    let outcome = read_within(&base, "41");
    assert!(
        matches!(outcome, Err(ConfinedReadError::Io { .. })),
        "{outcome:?}"
    );
}

#[test]
fn sec005_link_loop_is_an_io_error() {
    let (_tmp, base) = base_dir();
    symlink("b", base.join("a")).unwrap();
    symlink("a", base.join("b")).unwrap();
    assert!(matches!(
        read_within(&base, "a").unwrap_err(),
        ConfinedReadError::Io { .. }
    ));
}

#[test]
fn sec005_fifo_is_rejected_without_blocking() {
    let (_tmp, base) = base_dir();
    let status = std::process::Command::new("mkfifo")
        .arg(base.join("model.bin"))
        .status()
        .unwrap();
    assert!(status.success());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_within(&base, "model.bin").map(|_| ()));
    });
    let outcome = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("read_within blocked on a FIFO");
    assert!(
        matches!(outcome, Err(ConfinedReadError::Io { .. })),
        "{outcome:?}"
    );
}

#[test]
fn sec005_swapping_a_directory_link_during_reads_never_returns_outside_bytes() {
    let (tmp, base) = base_dir();
    let (inside, outside) = (base.join("real"), tmp.path().join("outside"));
    fs::create_dir(&inside).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(inside.join("model.bin"), b"INSIDE").unwrap();
    fs::write(outside.join("model.bin"), b"OUTSIDE").unwrap();
    let link = base.join("d");
    symlink(&inside, &link).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let swaps = Arc::new(AtomicU32::new(0));
    let flipper = {
        let (stop, swaps, link) = (Arc::clone(&stop), Arc::clone(&swaps), link.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let target = if swaps.load(Ordering::SeqCst).is_multiple_of(2) {
                    &outside
                } else {
                    &inside
                };
                let staged = link.with_extension("swap");
                symlink(target, &staged).unwrap();
                fs::rename(&staged, &link).unwrap();
                swaps.fetch_add(1, Ordering::SeqCst);
            }
        })
    };

    let deadline = Instant::now() + Duration::from_secs(5);
    let (mut iterations, mut inside_reads) = (0u32, 0u32);
    while (iterations < 3000 || inside_reads == 0 || swaps.load(Ordering::SeqCst) == 0)
        && Instant::now() < deadline
    {
        if let Ok(bytes) = read_within(&base, "d/model.bin") {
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
    assert!(
        inside_reads > 0,
        "no read succeeded in {iterations} attempts"
    );
}

fn alternate_file_and_link(stop: &AtomicBool, model: &Path, link_target: &Path) -> u32 {
    let staged = model.with_extension("swap");
    let mut swaps = 0;
    while !stop.load(Ordering::SeqCst) {
        symlink(link_target, &staged).unwrap();
        fs::rename(&staged, model).unwrap();
        fs::write(&staged, b"INSIDE").unwrap();
        fs::rename(&staged, model).unwrap();
        swaps += 1;
    }
    swaps
}

/// Reads `relative` for two seconds while `swap` runs. Every read must give `INSIDE`.
fn assert_reads_succeed_during(
    base: &Path,
    relative: &str,
    swap: impl FnOnce(&AtomicBool) -> u32 + Send,
) {
    let stop = AtomicBool::new(false);
    let (failures, swaps) = std::thread::scope(|scope| {
        let swapper = scope.spawn(|| swap(&stop));
        let deadline = Instant::now() + Duration::from_secs(2);
        let failures: Vec<_> =
            std::iter::from_fn(|| (Instant::now() < deadline).then(|| read_within(base, relative)))
                .filter(|read| !matches!(read, Ok(bytes) if bytes == b"INSIDE"))
                .collect();
        stop.store(true, Ordering::SeqCst);
        (failures, swapper.join().unwrap())
    });

    assert!(swaps > 0, "nothing was swapped");
    assert!(
        failures.is_empty(),
        "{} reads failed, first: {:?}",
        failures.len(),
        failures.first()
    );
}

#[test]
fn sec005_every_read_succeeds_while_a_file_and_a_link_inside_the_base_swap() {
    let (_tmp, base) = base_dir();
    let (model, target) = (base.join("model.bin"), base.join("target.bin"));
    fs::write(&model, b"INSIDE").unwrap();
    fs::write(&target, b"INSIDE").unwrap();
    assert_reads_succeed_during(&base, "model.bin", |stop| {
        alternate_file_and_link(stop, &model, &target)
    });
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn sec005_every_read_succeeds_while_a_directory_and_a_link_inside_the_base_swap() {
    use rustix::fs::{renameat_with, RenameFlags, CWD};

    let (_tmp, base) = base_dir();
    for name in ["voices", "target"] {
        fs::create_dir(base.join(name)).unwrap();
        fs::write(base.join(name).join("model.bin"), b"INSIDE").unwrap();
    }
    let (voices, link) = (base.join("voices"), base.join("link"));
    symlink("target", &link).unwrap();
    assert_reads_succeed_during(&base, "voices/model.bin", |stop| {
        let mut swaps = 0;
        while !stop.load(Ordering::SeqCst) {
            renameat_with(CWD, &voices, CWD, &link, RenameFlags::EXCHANGE).unwrap();
            swaps += 1;
        }
        swaps
    });
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn sec005_directories_with_search_permission_only_are_walked() {
    use std::os::unix::fs::PermissionsExt;
    let set_mode = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let (_tmp, base) = base_dir();
    let real = base.join("real");
    fs::create_dir(&real).unwrap();
    fs::write(real.join("m.bin"), b"search").unwrap();
    symlink("real", base.join("link")).unwrap();
    symlink(base.join("real"), base.join("absolute")).unwrap();
    set_mode(&real, 0o111);
    set_mode(&base, 0o111);
    let ignores_modes = fs::read_dir(&base).is_ok();
    let reads = ["real/m.bin", "link/m.bin", "absolute/m.bin"].map(|path| read_within(&base, path));
    set_mode(&base, 0o755);
    set_mode(&real, 0o755);
    if ignores_modes {
        eprintln!("SKIP: this user may read a directory without read permission");
        return;
    }
    for read in reads {
        assert_eq!(read.unwrap(), b"search");
    }
}
