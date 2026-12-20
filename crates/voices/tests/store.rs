//! The on-disk side of the manager: classification, removal, recovery and per-voice locking
//! (RULE-159, 205, 206, 207). Disk state is seeded through the documented layout under
//! `<voices dir>/<model type>/<key>/` and `.old/`, `.trash/`, `.staging/`.
mod common;

use common::*;
use dengjen_voices::{
    Config, InstalledVoice, Inventory, Response, Transport, VoiceError, VoiceManager, VoiceResult,
};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;

fn sidecar(name: &str, files: Option<&[&str]>) -> String {
    let mut value = serde_json::json!({"model_type": "piper", "name": name, "language": "xx"});
    if let Some(files) = files {
        value["files"] = serde_json::json!(files);
    }
    value.to_string()
}

fn seed(dir: &Path, key: &str, sidecar: Option<&str>, files: &[&str]) {
    let voice = dir.join("piper").join(key);
    fs::create_dir_all(&voice).unwrap();
    for name in files {
        fs::write(voice.join(name), b"x").unwrap();
    }
    if let Some(text) = sidecar {
        fs::write(voice.join("voice.json"), text).unwrap();
    }
}

fn plain(dir: &Path) -> VoiceManager<Fake> {
    manager(dir, Fake::empty().0)
}

fn listed(key: &str, name: &str) -> InstalledVoice {
    InstalledVoice {
        key: key.into(),
        model_type: "piper".into(),
        name: name.into(),
        language: "xx".into(),
        description: String::new(),
    }
}

// ---- RULE-206 classification ----

#[test]
fn rule206_a_voice_with_all_its_recorded_files_is_installed() {
    let dir = tmp();
    seed(
        dir.path(),
        "ku_a",
        Some(&sidecar("A", Some(&["a.onnx", "b.json"]))),
        &["a.onnx", "b.json"],
    );
    let inventory = plain(dir.path()).inventory().unwrap();
    assert_eq!(
        inventory,
        Inventory {
            installed: vec![listed("ku_a", "A")],
            damaged: vec![]
        }
    );
}

#[test]
fn rule206_a_voice_missing_a_recorded_file_is_damaged_not_installed() {
    let dir = tmp();
    seed(
        dir.path(),
        "ku_a",
        Some(&sidecar("A", Some(&["a.onnx", "b.json"]))),
        &["a.onnx"],
    );
    let manager = plain(dir.path());
    assert_eq!(manager.installed(), Ok(vec![]));
    assert_eq!(manager.damaged(), Ok(vec!["ku_a".to_owned()]));
}

#[test]
fn rule206_a_recorded_name_that_is_not_a_plain_file_name_marks_the_voice_damaged() {
    let dir = tmp();
    seed(
        dir.path(),
        "ku_a",
        Some(&sidecar("A", Some(&["a.onnx", "sub/b.json"]))),
        &["a.onnx"],
    );
    fs::create_dir_all(dir.path().join("piper/ku_a/sub")).unwrap();
    fs::write(dir.path().join("piper/ku_a/sub/b.json"), b"x").unwrap();
    seed(
        dir.path(),
        "ku_b",
        Some(&sidecar("B", Some(&["../a.onnx"]))),
        &[],
    );
    let inventory = plain(dir.path()).inventory().unwrap();
    assert_eq!(inventory.installed, vec![]);
    assert_eq!(inventory.damaged, ["ku_a", "ku_b"]);
}

#[test]
fn rule206_a_recorded_directory_is_not_a_file() {
    let dir = tmp();
    seed(
        dir.path(),
        "ku_a",
        Some(&sidecar("A", Some(&["a.onnx"]))),
        &[],
    );
    fs::create_dir_all(dir.path().join("piper/ku_a/a.onnx")).unwrap();
    assert_eq!(plain(dir.path()).damaged(), Ok(vec!["ku_a".to_owned()]));
}

#[test]
fn rule206_a_sidecar_without_a_file_list_needs_the_config_and_the_model() {
    let dir = tmp();
    let record = sidecar("old", None);
    seed(
        dir.path(),
        "ku_full",
        Some(&record),
        &["ku_full.onnx", "ku_full.onnx.json"],
    );
    seed(dir.path(), "ku_half", Some(&record), &["ku_half.onnx.json"]);
    seed(dir.path(), "ku_none", Some(&record), &[]);
    let inventory = plain(dir.path()).inventory().unwrap();
    assert_eq!(inventory.installed, vec![listed("ku_full", "old")]);
    assert_eq!(inventory.damaged, ["ku_half", "ku_none"]);
}

#[test]
fn rule206_an_empty_file_list_counts_as_installed() {
    let dir = tmp();
    seed(dir.path(), "ku_a", Some(&sidecar("A", Some(&[]))), &[]);
    assert_eq!(plain(dir.path()).installed(), Ok(vec![listed("ku_a", "A")]));
}

#[test]
fn rule206_folders_without_a_readable_record_or_with_a_bad_key_are_in_neither_list() {
    let dir = tmp();
    seed(dir.path(), "no_record", None, &["no_record.onnx"]);
    seed(dir.path(), "corrupt", Some("{not json"), &["corrupt.onnx"]);
    seed(dir.path(), "bad key", Some(&sidecar("B", Some(&[]))), &[]);
    seed(dir.path(), ".hidden", Some(&sidecar("H", Some(&[]))), &[]);
    fs::write(dir.path().join("piper").join("stray-file"), b"x").unwrap();
    let inventory = plain(dir.path()).inventory().unwrap();
    assert_eq!(inventory, Inventory::default());
}

#[test]
fn rule206_both_lists_are_sorted_by_key_and_no_voice_is_in_both() {
    let dir = tmp();
    for key in ["ku_c", "ku_a", "ku_e"] {
        seed(
            dir.path(),
            key,
            Some(&sidecar(key, Some(&["m.onnx"]))),
            &["m.onnx"],
        );
    }
    for key in ["ku_d", "ku_b"] {
        seed(dir.path(), key, Some(&sidecar(key, Some(&["m.onnx"]))), &[]);
    }
    let inventory = plain(dir.path()).inventory().unwrap();
    let keys: Vec<&str> = inventory.installed.iter().map(|v| v.key.as_str()).collect();
    assert_eq!(keys, ["ku_a", "ku_c", "ku_e"]);
    assert_eq!(inventory.damaged, ["ku_b", "ku_d"]);
}

#[test]
fn rule206_the_record_supplies_name_language_and_description() {
    let dir = tmp();
    let record = r#"{"model_type":"piper","name":"Berfin","language":"ku_TR","description":"warm","files":[]}"#;
    seed(dir.path(), "ku_a", Some(record), &[]);
    assert_eq!(
        plain(dir.path()).installed(),
        Ok(vec![InstalledVoice {
            key: "ku_a".into(),
            model_type: "piper".into(),
            name: "Berfin".into(),
            language: "ku_TR".into(),
            description: "warm".into(),
        }])
    );
}

#[test]
fn rule206_nothing_is_installed_before_anything_is_installed() {
    let dir = tmp();
    let manager = plain(dir.path());
    assert_eq!(manager.installed(), Ok(vec![]));
    assert_eq!(manager.damaged(), Ok(vec![]));
    assert_eq!(manager.inventory(), Ok(Inventory::default()));
}

#[test]
fn rule206_the_inventory_lists_only_its_own_model_type() {
    let dir = tmp();
    let (f, other) = (Fixture::new(), tmp());
    seed(dir.path(), "ku_a", Some(&sidecar("A", Some(&[]))), &[]);
    let cfg = Config {
        model_type: "kokoro".into(),
        ..config(dir.path())
    };
    let kokoro = VoiceManager::new(cfg, Fake::serving(&f).0).unwrap();
    assert_eq!(kokoro.installed(), Ok(vec![]));
    drop(other);
}

// ---- RULE-207 removal ----

#[test]
fn rule207_remove_deletes_an_installed_voice_and_reports_a_second_removal() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();

    assert_eq!(manager.remove(KEY), Ok(()));

    assert!(manager.installed().unwrap().is_empty());
    assert!(!installed_dir(dir.path()).exists());
    assert!(!dir.path().join(".trash").join("piper").join(KEY).exists());
    assert_eq!(
        manager.remove(KEY),
        Err(VoiceError::NotInstalled(KEY.into()))
    );
}

#[test]
fn rule207_removing_a_voice_that_was_never_installed_fails_with_not_installed() {
    let dir = tmp();
    assert_eq!(
        plain(dir.path()).remove("ku_none"),
        Err(VoiceError::NotInstalled("ku_none".into()))
    );
}

#[test]
fn rule207_an_unsafe_key_is_rejected_before_any_lock_file_is_made() {
    let dir = tmp();
    assert_eq!(
        plain(dir.path()).remove("../x"),
        Err(VoiceError::InvalidKey("../x".into()))
    );
    assert!(!dir.path().join(".locks").exists());
    assert!(!dir.path().join("x.lock").exists());
}

#[cfg(windows)]
#[test]
fn rule207_remove_leaves_the_voice_untouched_when_a_file_is_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tmp();
    seed(
        dir.path(),
        "ku_a",
        Some(&sidecar("A", Some(&["m.onnx"]))),
        &["m.onnx"],
    );
    let path = dir.path().join("piper").join("ku_a").join("m.onnx");
    let _open = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let manager = plain(dir.path());

    assert!(matches!(manager.remove("ku_a"), Err(VoiceError::Io(..))));

    assert!(path.exists());
    assert_eq!(manager.installed(), Ok(vec![listed("ku_a", "A")]));
}

#[test]
fn rule207_a_damaged_voice_can_be_removed() {
    let dir = tmp();
    seed(
        dir.path(),
        "ku_a",
        Some(&sidecar("A", Some(&["gone.onnx"]))),
        &[],
    );
    let manager = plain(dir.path());
    assert_eq!(manager.damaged(), Ok(vec!["ku_a".to_owned()]));

    assert_eq!(manager.remove("ku_a"), Ok(()));

    assert_eq!(manager.damaged(), Ok(vec![]));
    assert!(!dir.path().join("piper/ku_a").exists());
}

#[test]
fn rule207_remove_clears_a_stale_backup_so_the_voice_stays_removed() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    write_at(&old_dir(dir.path()).join("m.onnx"), b"v0");

    assert_eq!(manager.remove(KEY), Ok(()));

    assert!(!old_dir(dir.path()).exists());
    assert!(!installed_dir(dir.path()).exists());
    let (empty, _state) = Fake::empty();
    let again = common::manager(dir.path(), empty);
    again.set_catalogue(dengjen_voices::Catalogue::from_slice(&f.catalogue_json()).unwrap());
    assert!(install(&again).is_err());
    assert!(!installed_dir(dir.path()).exists());
}

#[test]
fn rule207_a_leftover_in_the_trash_does_not_resurrect_a_removed_voice() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    manager.remove(KEY).unwrap();
    let trash = dir.path().join(".trash").join("piper").join(KEY);
    write_at(&trash.join("m.onnx"), b"x");

    assert_eq!(
        manager.remove(KEY),
        Err(VoiceError::NotInstalled(KEY.into()))
    );

    assert!(!trash.exists());
    assert!(!installed_dir(dir.path()).exists());
}

#[test]
fn rule207_removal_leaves_the_partial_downloads_in_staging() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    state.set_status(JSON_URL, Some(500));
    assert!(install(&manager).is_err());
    let before = names_in(&staging_dir(dir.path()));
    assert!(!before.is_empty());

    assert_eq!(
        manager.remove(KEY),
        Err(VoiceError::NotInstalled(KEY.into()))
    );

    assert_eq!(names_in(&staging_dir(dir.path())), before);
}

// ---- RULE-205 recovery ----

fn strand(dir: &Path) {
    let old = old_dir(dir);
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::rename(installed_dir(dir), old).unwrap();
}

#[test]
fn rule205_a_stranded_backup_is_invisible_until_the_next_change_restores_it() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    install(&manager).unwrap();
    strand(dir.path());

    assert_eq!(manager.installed(), Ok(vec![]));
    assert_eq!(manager.damaged(), Ok(vec![]));

    state.set_status(CARD_URL, Some(500));
    assert!(install(&manager).is_err());

    assert_eq!(manager.installed().unwrap().len(), 1);
    assert_eq!(
        fs::read(installed_dir(dir.path()).join(ONNX_NAME)).unwrap(),
        f.onnx
    );
    assert!(!old_dir(dir.path()).exists());
}

#[test]
fn rule205_a_successful_install_over_a_stranded_backup_ends_with_the_new_version() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    strand(dir.path());
    let newer = Fixture {
        json: b"{\"audio\":{\"v\":2}}".to_vec(),
        ..Fixture::new()
    };
    let second = ready(dir.path(), Fake::serving(&newer).0);

    install(&second).unwrap();

    assert_eq!(
        fs::read(installed_dir(dir.path()).join(JSON_NAME)).unwrap(),
        newer.json
    );
    assert!(!old_dir(dir.path()).exists());
}

#[test]
fn rule205_removal_restores_then_removes_a_stranded_voice() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    strand(dir.path());

    assert_eq!(manager.remove(KEY), Ok(()));

    assert!(!old_dir(dir.path()).exists());
    assert!(!installed_dir(dir.path()).exists());
    assert_eq!(
        manager.remove(KEY),
        Err(VoiceError::NotInstalled(KEY.into()))
    );
}

#[test]
fn rule205_a_backup_beside_an_existing_install_is_left_alone() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    install(&manager).unwrap();
    write_at(&old_dir(dir.path()).join("m.onnx"), b"v0");
    state.set_status(CARD_URL, Some(500));

    assert!(install(&manager).is_err());

    assert_eq!(
        fs::read(installed_dir(dir.path()).join(ONNX_NAME)).unwrap(),
        f.onnx
    );
    assert_eq!(fs::read(old_dir(dir.path()).join("m.onnx")).unwrap(), b"v0");
}

// ---- RULE-159 per-voice lock ----

struct Gated {
    inner: Fake,
    entered: Mutex<Sender<()>>,
    release: Mutex<Receiver<()>>,
}

impl Transport for Gated {
    fn get(&self, url: &str, range_from: Option<u64>) -> VoiceResult<Response> {
        if url == ONNX_URL {
            self.entered.lock().unwrap().send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(20))
                .unwrap();
        }
        self.inner.get(url, range_from)
    }
}

#[test]
fn rule159_a_second_install_or_removal_of_a_running_voice_fails_at_once_with_busy() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, _state) = Fake::serving(&f);
    let ((entered_tx, entered_rx), (release_tx, release_rx)) = (channel(), channel());
    let gated = Gated {
        inner: fake,
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
    };
    let manager = common::manager(dir.path(), gated);
    assert_eq!(manager.fetch_catalogue(), Ok(1));

    std::thread::scope(|scope| {
        let running = scope.spawn(|| install(&manager));
        entered_rx.recv_timeout(Duration::from_secs(20)).unwrap();

        assert_eq!(install(&manager), Err(VoiceError::Busy(KEY.into())));
        assert_eq!(manager.remove(KEY), Err(VoiceError::Busy(KEY.into())));
        assert_eq!(
            manager.remove("ku_other"),
            Err(VoiceError::NotInstalled("ku_other".into()))
        );
        assert_eq!(
            VoiceError::Busy(KEY.into()).to_string(),
            format!("voice {KEY} is being changed by another call")
        );

        release_tx.send(()).unwrap();
        assert_eq!(running.join().unwrap(), Ok(()));
    });

    assert_eq!(manager.installed().unwrap().len(), 1);
    assert_eq!(manager.remove(KEY), Ok(()));
}

#[test]
fn rule159_the_lock_is_released_when_an_install_fails() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    state.set_status(CARD_URL, Some(500));
    assert!(matches!(install(&manager), Err(VoiceError::Network(_))));
    state.set_status(CARD_URL, None);
    assert_eq!(install(&manager), Ok(()));
    assert_eq!(manager.remove(KEY), Ok(()));
}

#[test]
fn rule159_model_types_sharing_a_voices_dir_keep_separate_voices() {
    let (f, dir) = (Fixture::new(), tmp());
    let piper = ready(dir.path(), Fake::serving(&f).0);
    let cfg = Config {
        model_type: "kokoro".into(),
        ..config(dir.path())
    };
    let kokoro = VoiceManager::new(cfg, Fake::serving(&f).0).unwrap();
    assert_eq!(kokoro.fetch_catalogue(), Ok(1));
    install(&piper).unwrap();
    install(&kokoro).unwrap();

    assert_eq!(piper.installed().unwrap()[0].model_type, "piper");
    assert_eq!(kokoro.installed().unwrap()[0].model_type, "kokoro");
    assert!(dir
        .path()
        .join("kokoro")
        .join(KEY)
        .join(ONNX_NAME)
        .is_file());

    assert_eq!(piper.remove(KEY), Ok(()));
    assert_eq!(piper.installed(), Ok(vec![]));
    assert_eq!(kokoro.installed().unwrap().len(), 1);
}

#[test]
fn rule159_an_unsafe_model_type_is_refused_when_the_manager_is_created() {
    let dir = tmp();
    let cfg = Config {
        model_type: "../piper".into(),
        ..config(dir.path())
    };
    let error = VoiceManager::new(cfg, Fake::empty().0).err();
    assert_eq!(error, Some(VoiceError::InvalidKey("../piper".into())));
}
