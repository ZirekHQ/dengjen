//! Catalogue refresh, install preconditions, resumable verified download and progress through a
//! fake in-memory `Transport` (RULE-071, 072, 085, 102, 203, 204). All digests are SHA-256.
mod common;

use common::*;
use dengjen_voices::{Catalogue, InstalledVoice, Progress, VoiceError};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn only_voice() -> InstalledVoice {
    InstalledVoice {
        key: KEY.into(),
        model_type: "piper".into(),
        name: "x".into(),
        language: "ku_TR".into(),
        description: String::new(),
    }
}

fn cancel_after_two_chunks(path: std::path::PathBuf) -> impl Fn() -> bool {
    move || fs::metadata(&path).is_ok_and(|meta| meta.len() >= 2 * CHUNK)
}

// ---- RULE-203 catalogue refresh ----

#[test]
fn rule203_fetch_returns_the_voice_count_and_caches_under_the_url_hash() {
    let (f, dir) = (Fixture::new(), tmp());
    ready(dir.path(), Fake::serving(&f).0);
    let cached = dir
        .path()
        .join(".catalogue")
        .join(format!("{}.json", sha256_hex(CATALOGUE_URL.as_bytes())));
    assert_eq!(read(&cached), f.catalogue_json());
}

#[test]
fn rule203_the_cached_catalogue_loads_offline_in_a_new_manager() {
    let (f, dir) = (Fixture::new(), tmp());
    ready(dir.path(), Fake::serving(&f).0);
    let (offline, state) = Fake::empty();
    let second = manager(dir.path(), offline);
    assert_eq!(second.list(None), Err(VoiceError::NoCatalogue));
    assert_eq!(second.load_cached_catalogue(), Ok(1));
    assert_eq!(second.list(Some("ku")).unwrap().len(), 1);
    assert!(second.list(Some("de")).unwrap().is_empty());
    assert!(state.requests().is_empty());
}

#[test]
fn rule203_the_cache_is_keyed_by_catalogue_address() {
    let (f, dir) = (Fixture::new(), tmp());
    ready(dir.path(), Fake::serving(&f).0);
    let mut other = config(dir.path());
    other.catalogue_url = "https://other.test/voices.json".into();
    let manager = dengjen_voices::VoiceManager::new(other, Fake::empty().0).unwrap();
    assert_eq!(
        manager.load_cached_catalogue(),
        Err(VoiceError::NoCatalogue)
    );
}

#[test]
fn rule203_nothing_is_loaded_before_a_fetch_or_cache_load() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = manager(dir.path(), Fake::serving(&f).0);
    assert_eq!(manager.list(None), Err(VoiceError::NoCatalogue));
    assert_eq!(install(&manager), Err(VoiceError::NoCatalogue));
    assert_eq!(
        manager.load_cached_catalogue(),
        Err(VoiceError::NoCatalogue)
    );
}

#[test]
fn rule203_a_bad_status_fails_with_the_status_and_address() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.files.lock().unwrap().remove(CATALOGUE_URL);
    let manager = manager(dir.path(), fake);
    assert_eq!(
        manager.fetch_catalogue(),
        Err(VoiceError::Network(format!("HTTP 404 for {CATALOGUE_URL}")))
    );
    assert_eq!(
        manager.load_cached_catalogue(),
        Err(VoiceError::NoCatalogue)
    );
}

#[test]
fn rule203_a_503_refresh_keeps_the_memory_and_cached_catalogues() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    state.set_status(CATALOGUE_URL, Some(503));

    assert_eq!(
        manager.fetch_catalogue(),
        Err(VoiceError::Network(format!("HTTP 503 for {CATALOGUE_URL}")))
    );

    assert_eq!(manager.list(None).unwrap().len(), 1);
    let cached = dengjen_voices::VoiceManager::new(config(dir.path()), Fake::empty().0).unwrap();
    assert_eq!(cached.load_cached_catalogue(), Ok(1));
}

#[test]
fn rule203_an_invalid_document_keeps_the_memory_and_cached_catalogues() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    state.put(CATALOGUE_URL, b"{not json");

    assert!(matches!(
        manager.fetch_catalogue(),
        Err(VoiceError::CatalogueParse(_))
    ));

    assert_eq!(manager.list(None).unwrap().len(), 1);
    let cached = dengjen_voices::VoiceManager::new(config(dir.path()), Fake::empty().0).unwrap();
    assert_eq!(cached.load_cached_catalogue(), Ok(1));
    assert_eq!(cached.list(None).unwrap()[0].key, KEY);
}

#[test]
fn rule203_a_body_over_four_mebibytes_is_refused() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.put(CATALOGUE_URL, &vec![b' '; 4 * 1024 * 1024 + 1]);
    let manager = manager(dir.path(), fake);
    assert_eq!(
        manager.fetch_catalogue(),
        Err(VoiceError::CatalogueParse(
            "catalogue exceeds the size limit".into()
        ))
    );
}

#[test]
fn rule203_a_cache_write_failure_keeps_the_previous_catalogue_active() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = manager(dir.path(), Fake::serving(&f).0);
    manager.set_catalogue(Catalogue::default());
    fs::write(dir.path().join(".catalogue"), b"").unwrap();

    assert!(matches!(manager.fetch_catalogue(), Err(VoiceError::Io(..))));

    assert_eq!(manager.list(None), Ok(Vec::new()));
}

#[test]
fn rule203_a_list_that_cannot_be_written_keeps_the_one_in_use() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    let name = format!("{}.json.tmp", sha256_hex(CATALOGUE_URL.as_bytes()));
    fs::create_dir(dir.path().join(".catalogue").join(name)).unwrap();
    state.put(CATALOGUE_URL, &catalogue_json("newer", &[("a.onnx", b"a")]));

    assert!(matches!(manager.fetch_catalogue(), Err(VoiceError::Io(..))));

    assert_eq!(manager.list(None).unwrap()[0].key, KEY);
}

#[cfg(unix)]
#[test]
fn rule203_an_unreadable_cache_file_does_not_block_a_new_unsigned_list() {
    use std::os::unix::fs::PermissionsExt;
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    let name = format!("{}.json", sha256_hex(CATALOGUE_URL.as_bytes()));
    let cached = dir.path().join(".catalogue").join(name);
    fs::set_permissions(&cached, fs::Permissions::from_mode(0o000)).unwrap();

    assert_eq!(manager.fetch_catalogue(), Ok(1));

    assert_eq!(read(&cached), f.catalogue_json());
}

#[test]
fn rule203_set_catalogue_replaces_the_active_catalogue() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    manager.set_catalogue(Catalogue::default());
    assert_eq!(manager.list(None), Ok(Vec::new()));
    manager.set_catalogue(Catalogue::from_slice(&f.catalogue_json()).unwrap());
    assert_eq!(manager.list(None).unwrap()[0].key, KEY);
}

// ---- RULE-204 install preconditions ----

#[test]
fn rule204_unknown_unsafe_and_unloaded_requests_are_rejected_in_that_order() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = manager(dir.path(), fake);
    assert_eq!(install(&manager), Err(VoiceError::NoCatalogue));
    assert_eq!(
        manager.install("../x", &mut |_| {}, &|| false),
        Err(VoiceError::InvalidKey("../x".into()))
    );
    manager.fetch_catalogue().unwrap();
    assert_eq!(
        manager.install("xx_XX-none-low", &mut |_| {}, &|| false),
        Err(VoiceError::UnknownVoice("xx_XX-none-low".into()))
    );
    assert_eq!(
        manager.install("../x", &mut |_| {}, &|| false),
        Err(VoiceError::InvalidKey("../x".into()))
    );
    assert!(state.file_requests().is_empty());
    for untouched in [".staging", ".locks", ".old", ".trash", "piper"] {
        assert!(!dir.path().join(untouched).exists(), "{untouched}");
    }
}

#[test]
fn rule204_an_already_installed_voice_can_be_installed_again_and_is_replaced() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    write_at(&installed_dir(dir.path()).join("leftover.txt"), b"old");

    assert_eq!(install(&manager), Ok(()));

    assert_eq!(
        names_in(&installed_dir(dir.path())),
        [CARD_NAME, ONNX_NAME, JSON_NAME, "voice.json"]
    );
    assert!(!old_dir(dir.path()).exists());
}

#[test]
fn rule204_a_catalogue_refresh_during_an_install_does_not_affect_it() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    let result = manager.install(
        KEY,
        &mut |_| manager.set_catalogue(Catalogue::default()),
        &|| false,
    );
    assert_eq!(result, Ok(()));
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
    assert_eq!(manager.list(None), Ok(Vec::new()));
}

#[test]
fn rule204_cancelling_before_any_byte_installs_nothing() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    let result = manager.install(KEY, &mut |_| {}, &|| true);
    assert_eq!(result, Err(VoiceError::Cancelled));
    assert!(manager.installed().unwrap().is_empty());
    assert!(!installed_dir(dir.path()).exists());
}

fn listed_with(phoneme_type: Value) -> Vec<u8> {
    let mut list: Value = serde_json::from_slice(&Fixture::new().catalogue_json()).unwrap();
    list[KEY]["phoneme_type"] = phoneme_type;
    serde_json::to_vec(&list).unwrap()
}

#[test]
fn an_unsupported_phoneme_type_is_refused_before_any_request() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.put(CATALOGUE_URL, &listed_with(json!("rules")));
    let manager = ready(dir.path(), fake);

    assert_eq!(
        install(&manager),
        Err(VoiceError::UnsupportedPhonemeType {
            key: KEY.into(),
            phoneme_type: "rules".into()
        })
    );
    assert_eq!(state.file_requests(), Vec::<String>::new());
    assert!(!dir.path().join(".staging").exists());
}

#[test]
fn a_supported_absent_or_null_phoneme_type_installs() {
    let f = Fixture::new();
    for list in [
        listed_with(json!("espeak")),
        listed_with(Value::Null),
        f.catalogue_json(),
    ] {
        let dir = tmp();
        let (fake, state) = Fake::serving(&f);
        state.put(CATALOGUE_URL, &list);
        let manager = ready(dir.path(), fake);
        assert_eq!(install(&manager), Ok(()));
        assert_eq!(manager.installed().unwrap(), [only_voice()]);
    }
}

// ---- RULE-102 / RULE-085 a complete install ----

#[test]
fn rule102_install_writes_every_file_the_sidecar_and_reports_progress() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    let mut events = Vec::new();

    manager
        .install(KEY, &mut |p| events.push(p), &|| false)
        .unwrap();

    let total = f.total();
    assert_eq!(events.last(), Some(&Progress { done: total, total }));
    let installed = installed_dir(dir.path());
    assert_eq!(read(&installed.join(ONNX_NAME)), f.onnx);
    assert_eq!(read(&installed.join(JSON_NAME)), f.json);
    assert_eq!(read(&installed.join(CARD_NAME)), b"abc");
    assert_eq!(
        names_in(&installed),
        [CARD_NAME, ONNX_NAME, JSON_NAME, "voice.json"]
    );
    assert!(!staging_dir(dir.path()).exists());
    assert_eq!(manager.installed().unwrap(), [only_voice()]);
    assert!(manager.damaged().unwrap().is_empty());
}

#[test]
fn rule102_the_sidecar_records_the_voice_and_its_file_names() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();

    let sidecar: serde_json::Value =
        serde_json::from_slice(&read(&installed_dir(dir.path()).join("voice.json"))).unwrap();

    assert_eq!(
        sidecar,
        serde_json::json!({
            "model_type": "piper", "name": "x", "language": "ku_TR", "description": "",
            "files": [CARD_NAME, ONNX_NAME, JSON_NAME]
        })
    );
}

#[test]
fn rule085_progress_is_monotonic_and_every_report_has_the_voice_total() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    let mut events = Vec::new();

    manager
        .install(KEY, &mut |p| events.push(p), &|| false)
        .unwrap();

    assert!(events.len() >= 2, "{events:?}");
    assert!(events.iter().all(|p| p.total == f.total()));
    assert!(events.windows(2).all(|pair| pair[0].done <= pair[1].done));
    assert!(
        events.first().is_some_and(|p| p.done < f.total()),
        "{events:?}"
    );
    assert_eq!(
        events.last(),
        Some(&Progress {
            done: f.total(),
            total: f.total()
        })
    );
}

#[test]
fn rule085_a_resumed_partial_counts_as_done_from_the_first_report() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    write_at(&part_path(dir.path(), ONNX_NAME, &f.onnx), &f.onnx[..1000]);
    let mut events = Vec::new();

    manager
        .install(KEY, &mut |p| events.push(p), &|| false)
        .unwrap();

    assert_eq!(
        events.last(),
        Some(&Progress {
            done: f.total(),
            total: f.total()
        })
    );
    assert!(events.windows(2).all(|pair| pair[0].done <= pair[1].done));
}

#[test]
fn rule085_the_first_report_includes_the_resumed_bytes() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    write_at(&part_path(dir.path(), CARD_NAME, &f.card), &f.card[..3]);
    let mut events = Vec::new();

    manager
        .install(KEY, &mut |p| events.push(p), &|| false)
        .unwrap();

    let first = Progress {
        done: 3,
        total: f.total(),
    };
    assert_eq!(events.first(), Some(&first), "{events:?}");
}

#[test]
fn rule085_a_file_already_finished_in_staging_counts_as_done() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    write_at(&staging_dir(dir.path()).join(ONNX_NAME), &f.onnx);
    let mut events = Vec::new();

    manager
        .install(KEY, &mut |p| events.push(p), &|| false)
        .unwrap();

    assert_eq!(
        events.last(),
        Some(&Progress {
            done: f.total(),
            total: f.total()
        })
    );
}

// ---- RULE-102 files of zero bytes ----

#[test]
fn rule102_a_file_of_zero_bytes_is_installed_without_a_request() {
    let (mut f, dir) = (Fixture::new(), tmp());
    f.card.clear();
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);

    assert_eq!(install(&manager), Ok(()));
    assert_eq!(install(&manager), Ok(()));

    assert_eq!(read(&installed_dir(dir.path()).join(CARD_NAME)), b"");
    assert_eq!(manager.installed().unwrap(), [only_voice()]);
    assert!(state.ranges_for(CARD_URL).is_empty());
}

#[test]
fn rule102_a_file_of_zero_bytes_still_needs_the_right_digest() {
    let (f, dir) = (Fixture::new(), tmp());
    let mut list: serde_json::Value = serde_json::from_slice(&f.catalogue_json()).unwrap();
    list[KEY]["files"]["ku/x/MODEL_CARD"]["size_bytes"] = 0.into();
    let (fake, state) = Fake::serving(&f);
    state.put(CATALOGUE_URL, &serde_json::to_vec(&list).unwrap());
    let manager = ready(dir.path(), fake);

    let error = install(&manager).unwrap_err();

    let part = part_path(dir.path(), CARD_NAME, &f.card);
    assert_eq!(error, VoiceError::DigestMismatch(part.clone()));
    assert!(!part.exists());
    assert!(manager.installed().unwrap().is_empty());
}

// ---- RULE-102 verification ----

#[test]
fn rule102_a_wrong_digest_fails_names_the_partial_and_installs_nothing() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.put(ONNX_URL, &vec![9; f.onnx.len()]);
    let manager = ready(dir.path(), fake);

    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    let error = install(&manager).unwrap_err();

    assert_eq!(error, VoiceError::DigestMismatch(part.clone()));
    assert_eq!(
        error.to_string(),
        format!("digest mismatch for {}", part.display())
    );
    assert!(!part.exists());
    assert!(!staging_dir(dir.path()).join(ONNX_NAME).exists());
    assert!(manager.installed().unwrap().is_empty());
}

#[test]
fn rule102_a_body_longer_than_the_catalogue_size_is_rejected_and_discarded() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.put(JSON_URL, &[f.json.clone(), vec![0; 5]].concat());
    let manager = ready(dir.path(), fake);

    let part = part_path(dir.path(), JSON_NAME, &f.json);
    let error = install(&manager).unwrap_err();

    assert_eq!(error, VoiceError::SizeMismatch(part.clone()));
    assert_eq!(
        error.to_string(),
        format!("size mismatch for {}", part.display())
    );
    assert!(!part.exists());
    assert!(!staging_dir(dir.path()).join(JSON_NAME).exists());
}

#[test]
fn rule102_an_endless_body_is_cut_off_one_byte_past_the_expected_size() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let counter = Arc::new(AtomicUsize::new(0));
    *state.endless.lock().unwrap() = Some((ONNX_URL.into(), counter.clone()));
    let manager = ready(dir.path(), fake);

    let error = install(&manager).unwrap_err();

    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    assert_eq!(error, VoiceError::SizeMismatch(part.clone()));
    assert!(counter.load(Ordering::SeqCst) <= f.onnx.len() + 1 + CHUNK as usize);
    assert!(!part.exists());
}

#[test]
fn rule102_a_short_body_fails_with_the_byte_counts_and_keeps_the_partial() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    state.set_cut(Some(1000));

    let error = install(&manager).unwrap_err();

    assert_eq!(
        error,
        VoiceError::Network(format!(
            "download ended after 1000 of {} bytes",
            f.onnx.len()
        ))
    );
    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    assert_eq!(read(&part), f.onnx[..1000]);
    state.set_cut(None);
    install(&manager).unwrap();
    assert_eq!(state.ranges_for(ONNX_URL), [None, Some(1000)]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule102_only_a_verified_file_gets_its_final_name() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.put(JSON_URL, &vec![b'z'; f.json.len()]);
    let manager = ready(dir.path(), fake);

    assert!(matches!(
        install(&manager),
        Err(VoiceError::DigestMismatch(_))
    ));

    assert_eq!(names_in(&staging_dir(dir.path())), [CARD_NAME, ONNX_NAME]);
}

// ---- RULE-071 server answers ----

#[test]
fn rule071_a_206_answer_appends_to_the_partial() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    write_at(&part_path(dir.path(), ONNX_NAME, &f.onnx), &f.onnx[..1000]);

    install(&manager).unwrap();

    assert_eq!(state.ranges_for(ONNX_URL), [Some(1000)]);
    assert_eq!(state.ranges_for(JSON_URL), [None]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule071_a_200_answer_to_a_range_request_overwrites_from_byte_zero() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_mode(Mode::Ignore);
    let manager = ready(dir.path(), fake);
    write_at(&part_path(dir.path(), ONNX_NAME, &f.onnx), &vec![9; 1000]);

    install(&manager).unwrap();

    assert_eq!(state.ranges_for(ONNX_URL), [Some(1000)]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule071_a_416_answer_deletes_the_partial_and_downloads_again_from_zero() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_mode(Mode::Reject);
    let manager = ready(dir.path(), fake);
    write_at(&part_path(dir.path(), ONNX_NAME, &f.onnx), &f.onnx[..1000]);

    install(&manager).unwrap();

    assert_eq!(state.ranges_for(ONNX_URL), [Some(1000), None]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule071_a_second_416_after_the_retry_is_an_error_and_leaves_no_partial() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_status(ONNX_URL, Some(416));
    let manager = ready(dir.path(), fake);
    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    write_at(&part, &f.onnx[..1000]);

    assert_eq!(
        install(&manager),
        Err(VoiceError::Network(format!("HTTP 416 for {ONNX_URL}")))
    );

    assert_eq!(state.ranges_for(ONNX_URL), [Some(1000), None]);
    assert!(!part.exists());
}

#[test]
fn rule071_a_416_without_a_partial_is_an_error_without_a_retry() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_status(ONNX_URL, Some(416));
    let manager = ready(dir.path(), fake);

    assert_eq!(
        install(&manager),
        Err(VoiceError::Network(format!("HTTP 416 for {ONNX_URL}")))
    );
    assert_eq!(state.ranges_for(ONNX_URL), [None]);
}

#[test]
fn rule071_every_other_status_fails_with_the_status_and_address() {
    for status in [201, 204, 301, 403, 404, 500, 503] {
        let (f, dir) = (Fixture::new(), tmp());
        let (fake, state) = Fake::serving(&f);
        state.set_status(ONNX_URL, Some(status));
        let manager = ready(dir.path(), fake);
        assert_eq!(
            install(&manager),
            Err(VoiceError::Network(format!("HTTP {status} for {ONNX_URL}"))),
            "{status}"
        );
        assert!(manager.installed().unwrap().is_empty());
    }
}

#[test]
fn rule071_a_partial_of_the_full_size_is_verified_without_any_request() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    write_at(&part_path(dir.path(), ONNX_NAME, &f.onnx), &f.onnx);

    install(&manager).unwrap();

    assert!(state.ranges_for(ONNX_URL).is_empty());
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule071_a_full_size_partial_with_the_wrong_content_is_rejected_without_a_request() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    write_at(&part, &vec![3; f.onnx.len()]);

    assert_eq!(
        install(&manager),
        Err(VoiceError::DigestMismatch(part.clone()))
    );

    assert!(state.ranges_for(ONNX_URL).is_empty());
    assert!(!part.exists());
}

#[test]
fn rule071_a_206_with_the_wrong_bytes_is_caught_only_by_the_digest() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_mode(Mode::Wrong206);
    let manager = ready(dir.path(), fake);
    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    write_at(&part, &f.onnx[..1000]);

    assert_eq!(
        install(&manager),
        Err(VoiceError::DigestMismatch(part.clone()))
    );

    assert!(!part.exists());
}

#[test]
fn rule071_cancel_then_reinstall_resumes_from_the_partial_file() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    let part = part_path(dir.path(), ONNX_NAME, &f.onnx);
    let cancel = cancel_after_two_chunks(part.clone());

    let first = manager.install(KEY, &mut |_| {}, &cancel);

    assert_eq!(first, Err(VoiceError::Cancelled));
    assert_eq!(fs::metadata(&part).unwrap().len(), 2 * CHUNK);
    install(&manager).unwrap();
    assert_eq!(state.ranges_for(ONNX_URL), [None, Some(2 * CHUNK)]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule071_a_server_that_ignores_range_still_yields_a_correct_file() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_mode(Mode::Ignore);
    let manager = ready(dir.path(), fake);
    let cancel = cancel_after_two_chunks(part_path(dir.path(), ONNX_NAME, &f.onnx));

    assert_eq!(
        manager.install(KEY, &mut |_| {}, &cancel),
        Err(VoiceError::Cancelled)
    );
    install(&manager).unwrap();

    assert_eq!(state.ranges_for(ONNX_URL), [None, Some(2 * CHUNK)]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule071_a_trailing_slash_on_the_base_address_is_ignored() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let mut cfg = config(dir.path());
    cfg.files_base_url = format!("{FILES}///");
    let manager = dengjen_voices::VoiceManager::new(cfg, fake).unwrap();
    manager.fetch_catalogue().unwrap();
    install(&manager).unwrap();
    let mut urls = state.file_requests();
    urls.sort();
    assert_eq!(urls, [CARD_URL, ONNX_URL, JSON_URL]);
}

#[test]
fn rule071_a_non_ascii_catalogue_path_is_requested_percent_encoded() {
    let (f, dir) = (Fixture::new(), tmp());
    let path = "pt/pt_PT/tugão/medium/pt_PT-tugao-medium.onnx";
    let (fake, state) = Fake::empty();
    state.put(
        CATALOGUE_URL,
        &catalogue_json("pt_PT-tugao-medium", &[(path, &f.json)]),
    );
    let encoded = format!("{FILES}/pt/pt_PT/tug%C3%A3o/medium/pt_PT-tugao-medium.onnx");
    state.put(&encoded, &f.json);
    let manager = ready(dir.path(), fake);

    manager
        .install("pt_PT-tugao-medium", &mut |_| {}, &|| false)
        .unwrap();

    assert_eq!(state.file_requests(), [encoded]);
    let installed = dir
        .path()
        .join("piper/pt_PT-tugao-medium/pt_PT-tugao-medium.onnx");
    assert_eq!(read(&installed), f.json);
}

// ---- RULE-072 resume point and staging ----

#[test]
fn rule072_a_partial_longer_than_the_expected_size_is_deleted_and_restarted() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    write_at(
        &part_path(dir.path(), JSON_NAME, &f.json),
        &vec![1; f.json.len() + 10],
    );

    install(&manager).unwrap();

    assert_eq!(state.ranges_for(JSON_URL), [None]);
    assert_eq!(read(&installed_dir(dir.path()).join(JSON_NAME)), f.json);
}

#[test]
fn rule072_a_partial_for_another_digest_is_discarded_and_never_shipped() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    let stale = staging_dir(dir.path()).join("ku_TR-x-medium.onnx.0000000000000000.part");
    write_at(&stale, &[7; 5000]);

    install(&manager).unwrap();

    assert!(state.requests().iter().all(|(_, range)| range.is_none()));
    assert!(!stale.exists());
    assert_eq!(
        names_in(&installed_dir(dir.path())),
        [CARD_NAME, ONNX_NAME, JSON_NAME, "voice.json"]
    );
}

#[test]
fn rule072_staging_keeps_only_wanted_partials_and_finished_files() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    state.set_status(JSON_URL, Some(500));
    let manager = ready(dir.path(), fake);
    let staging = staging_dir(dir.path());
    write_at(&staging.join("junk.txt"), b"junk");
    write_at(
        &staging.join("ku_TR-x-medium.onnx.0000000000000000.part"),
        b"stale",
    );
    let wanted = part_path(dir.path(), JSON_NAME, &f.json);
    write_at(&wanted, &f.json[..4]);
    state.set_status(JSON_URL, Some(500));

    assert!(matches!(install(&manager), Err(VoiceError::Network(_))));

    let prefix = &sha256_hex(&f.json)[..16];
    assert_eq!(
        names_in(&staging),
        [
            CARD_NAME.to_owned(),
            ONNX_NAME.to_owned(),
            format!("{JSON_NAME}.{prefix}.part")
        ]
    );
    assert_eq!(read(&wanted), f.json[..4]);
}

fn holds_only_regular_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .unwrap()
        .all(|entry| entry.unwrap().file_type().unwrap().is_file())
}

/// Installs the voice after `prepare` has filled its staging folder.
fn install_after(prepare: impl FnOnce(&Path)) {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, _) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    let staging = staging_dir(dir.path());
    fs::create_dir_all(&staging).unwrap();
    prepare(&staging);

    install(&manager).unwrap();

    let installed = installed_dir(dir.path());
    assert!(holds_only_regular_files(&installed));
    assert_eq!(read(&installed.join(ONNX_NAME)), f.onnx);
    assert_eq!(read(&installed.join(JSON_NAME)), f.json);
}

fn install_with_folder_in_staging(folder: &Path) {
    let junk = folder.join("inner").join("junk.txt");
    install_after(|staging| write_at(&staging.join(junk), b"junk"));
}

#[cfg(unix)]
fn link_folder(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// A junction, because a symbolic link needs a privilege on Windows.
#[cfg(windows)]
fn link_folder(target: &Path, link: &Path) {
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([link, target])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn rule072_a_stray_folder_in_staging_is_deleted() {
    install_with_folder_in_staging(Path::new("a-folder"));
}

#[test]
fn rule072_an_empty_folder_in_staging_is_deleted() {
    install_after(|staging| fs::create_dir(staging.join("a-folder")).unwrap());
}

#[test]
fn rule072_a_folder_named_like_a_voice_file_is_deleted() {
    install_with_folder_in_staging(Path::new(ONNX_NAME));
}

#[test]
fn rule072_a_folder_named_like_a_partial_download_is_deleted() {
    let part = part_path(Path::new(""), ONNX_NAME, &Fixture::new().onnx);
    install_with_folder_in_staging(Path::new(part.file_name().unwrap()));
}

#[test]
fn rule072_a_folder_is_deleted_and_the_partial_beside_it_is_kept() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    let stray = staging_dir(dir.path()).join("a-folder");
    write_at(&stray.join("junk.txt"), b"junk");
    let wanted = part_path(dir.path(), JSON_NAME, &f.json);
    write_at(&wanted, &f.json[..4]);
    state.set_status(JSON_URL, Some(500));

    assert!(matches!(install(&manager), Err(VoiceError::Network(_))));

    assert!(!stray.exists());
    assert_eq!(read(&wanted), f.json[..4]);
}

#[test]
fn rule072_a_link_to_an_outside_folder_is_deleted_and_the_folder_is_kept() {
    let outside = tmp();
    let kept = outside.path().join("kept.txt");
    write_at(&kept, b"kept");

    install_after(|staging| link_folder(outside.path(), &staging.join("a-link")));

    assert_eq!(read(&kept), b"kept");
}

#[cfg(unix)]
#[test]
fn rule072_a_partial_that_links_to_an_outside_file_never_changes_that_file() {
    let outside = tmp();
    let kept = outside.path().join("kept.txt");
    write_at(&kept, b"kept");
    let part = part_path(Path::new(""), ONNX_NAME, &Fixture::new().onnx);

    install_after(|staging| {
        std::os::unix::fs::symlink(&kept, staging.join(part.file_name().unwrap())).unwrap();
    });

    assert_eq!(read(&kept), b"kept");
}

#[cfg(unix)]
#[test]
fn rule072_a_finished_file_that_is_a_link_is_downloaded_again() {
    let outside = tmp();
    let copy = outside.path().join("copy.onnx");
    write_at(&copy, &Fixture::new().onnx);

    install_after(|staging| {
        std::os::unix::fs::symlink(&copy, staging.join(ONNX_NAME)).unwrap();
    });

    assert_eq!(read(&copy), Fixture::new().onnx);
}

#[test]
fn rule072_a_finished_file_in_staging_is_kept_when_size_and_digest_match() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    write_at(&staging_dir(dir.path()).join(ONNX_NAME), &f.onnx);

    install(&manager).unwrap();

    assert!(state.ranges_for(ONNX_URL).is_empty());
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule072_a_finished_file_with_the_right_size_but_wrong_content_is_downloaded_again() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    write_at(
        &staging_dir(dir.path()).join(ONNX_NAME),
        &vec![0; f.onnx.len()],
    );

    install(&manager).unwrap();

    assert_eq!(state.ranges_for(ONNX_URL), [None]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule072_a_finished_file_with_the_wrong_size_is_downloaded_again() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    write_at(&staging_dir(dir.path()).join(ONNX_NAME), &f.onnx[..10]);

    install(&manager).unwrap();

    assert_eq!(state.ranges_for(ONNX_URL), [None]);
    assert_eq!(read(&installed_dir(dir.path()).join(ONNX_NAME)), f.onnx);
}

#[test]
fn rule072_a_failure_on_a_later_file_keeps_the_verified_earlier_files() {
    let (f, dir) = (Fixture::new(), tmp());
    let (fake, state) = Fake::serving(&f);
    let manager = ready(dir.path(), fake);
    state.set_status(JSON_URL, Some(500));

    assert_eq!(
        install(&manager),
        Err(VoiceError::Network(format!("HTTP 500 for {JSON_URL}")))
    );
    state.set_status(JSON_URL, None);
    install(&manager).unwrap();

    let count = |url: &str| state.ranges_for(url).len();
    assert_eq!(
        (count(ONNX_URL), count(CARD_URL), count(JSON_URL)),
        (1, 1, 2)
    );
}

#[test]
fn rule072_a_failed_reinstall_keeps_the_previous_voice() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    let (empty, _state) = Fake::empty();
    let broken = common::manager(dir.path(), empty);
    broken.set_catalogue(Catalogue::from_slice(&f.catalogue_json()).unwrap());

    assert_eq!(
        install(&broken),
        Err(VoiceError::Network(format!("HTTP 404 for {CARD_URL}")))
    );

    let installed = installed_dir(dir.path());
    assert_eq!(read(&installed.join(ONNX_NAME)), f.onnx);
    assert_eq!(broken.installed().unwrap(), [only_voice()]);
}

#[test]
fn rule072_a_link_in_place_of_the_staging_folder_is_not_followed() {
    let (f, dir, outside) = (Fixture::new(), tmp(), tmp());
    let kept = outside.path().join("kept.txt");
    write_at(&kept, b"kept");
    let staging = staging_dir(dir.path());
    fs::create_dir_all(staging.parent().unwrap()).unwrap();
    link_folder(outside.path(), &staging);

    install(&ready(dir.path(), Fake::serving(&f).0)).unwrap();

    assert_eq!(names_in(outside.path()), ["kept.txt"]);
    assert_eq!(read(&kept), b"kept");
    assert_eq!(read(&installed_dir(dir.path()).join(JSON_NAME)), f.json);
}

fn newer_fixture() -> Fixture {
    Fixture {
        json: b"{\"audio\":{\"v\":2}}".to_vec(),
        ..Fixture::new()
    }
}

#[test]
fn rule072_a_cancel_after_the_last_file_keeps_the_old_voice() {
    let (f, dir) = (Fixture::new(), tmp());
    install(&ready(dir.path(), Fake::serving(&f).0)).unwrap();
    let second = ready(dir.path(), Fake::serving(&newer_fixture()).0);
    let staged = staging_dir(dir.path()).join("voice.json");

    let result = second.install(KEY, &mut |_| {}, &|| staged.exists());

    assert_eq!(result, Err(VoiceError::Cancelled));
    assert_eq!(read(&installed_dir(dir.path()).join(JSON_NAME)), f.json);
    assert_eq!(second.installed().unwrap(), [only_voice()]);
}

#[cfg(unix)]
#[test]
fn rule072_a_replace_that_cannot_be_flushed_to_disk_restores_the_old_voice() {
    use std::os::unix::fs::PermissionsExt;
    let (f, dir) = (Fixture::new(), tmp());
    install(&ready(dir.path(), Fake::serving(&f).0)).unwrap();
    let second = ready(dir.path(), Fake::serving(&newer_fixture()).0);
    let voices = installed_dir(dir.path()).parent().unwrap().to_owned();
    fs::set_permissions(&voices, fs::Permissions::from_mode(0o300)).unwrap();
    let is_root = fs::File::open(&voices).is_ok();

    let result = install(&second);

    fs::set_permissions(&voices, fs::Permissions::from_mode(0o755)).unwrap();
    if is_root {
        eprintln!("skipped: root can open every folder");
        return;
    }
    assert!(matches!(result, Err(VoiceError::Io(..))), "{result:?}");
    assert_eq!(read(&installed_dir(dir.path()).join(JSON_NAME)), f.json);
    assert_eq!(second.installed().unwrap(), [only_voice()]);
}

#[test]
fn rule072_reinstalling_with_new_content_replaces_the_old_files() {
    let (f, dir) = (Fixture::new(), tmp());
    let manager = ready(dir.path(), Fake::serving(&f).0);
    install(&manager).unwrap();
    let newer = Fixture {
        json: b"{\"audio\":{\"v\":2}}".to_vec(),
        ..Fixture::new()
    };
    let (fake, _state) = Fake::serving(&newer);
    let second = ready(dir.path(), fake);

    install(&second).unwrap();

    assert_eq!(read(&installed_dir(dir.path()).join(JSON_NAME)), newer.json);
    assert_eq!(second.installed().unwrap(), [only_voice()]);
}
