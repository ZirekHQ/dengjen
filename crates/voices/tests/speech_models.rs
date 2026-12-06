use bzip2::write::BzEncoder;
use bzip2::Compression;
use dengjen_stt::catalogue::{ModelEntry, CATALOGUE};
use dengjen_voices::{
    Catalogue, Config, Response, Transport, VoiceError, VoiceManager, VoiceResult, STT_MODEL_TYPE,
};
use sha2::{Digest as _, Sha256};
use std::cell::Cell;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};

const ARCHIVE: &str = "tiny-model.tar.bz2";
const BASE: &str = "https://models.test";
const ID: &str = "tiny-model";

struct Serve {
    archive: Vec<u8>,
    requested: Arc<Mutex<Vec<String>>>,
}

impl Transport for Serve {
    fn get(&self, url: &str, _range_from: Option<u64>) -> VoiceResult<Response> {
        self.requested.lock().unwrap().push(url.to_owned());
        Ok(Response {
            status: 200,
            content_range_total: None,
            body: Box::new(Cursor::new(self.archive.clone())),
        })
    }
}

fn sha256(bytes: &[u8]) -> &'static str {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Box::leak(hex.into_boxed_str())
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(BzEncoder::new(Vec::new(), Compression::fast()));
    for (path, data) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, path, *data).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn model() -> Vec<u8> {
    (0..300 * 1024).map(|i| (i % 251) as u8).collect()
}

fn full_archive() -> Vec<u8> {
    archive(&[
        ("tiny/model.int8.onnx", &model()),
        ("tiny/tokens.txt", b"a 1\n"),
        ("tiny/test_wavs/tokens.txt", b"nested decoy"),
        ("tiny/README.md", b"not installed"),
    ])
}

fn entry(archive: &[u8], tokens: &[u8]) -> ModelEntry {
    ModelEntry {
        id: ID,
        parameters: "300M",
        release: "2026-01-01",
        archive_url: "https://models.test/tiny-model.tar.bz2",
        archive_bytes: archive.len() as u64,
        archive_sha256: sha256(archive),
        model_bytes: model().len() as u64,
        model_sha256: sha256(&model()),
        tokens_sha256: sha256(tokens),
    }
}

fn config(dir: &Path, base: &str) -> Config {
    Config {
        voices_dir: dir.to_path_buf(),
        model_type: STT_MODEL_TYPE.to_owned(),
        catalogue_url: String::new(),
        files_base_url: base.to_owned(),
    }
}

fn manager(dir: &Path, archive: Vec<u8>, entry: ModelEntry) -> VoiceManager<Serve> {
    let serve = Serve {
        archive,
        requested: Arc::default(),
    };
    let manager = VoiceManager::new(config(dir, BASE), serve).unwrap();
    manager.set_catalogue(Catalogue::speech_models(&[entry]).unwrap());
    manager
}

fn install(manager: &VoiceManager<Serve>) -> VoiceResult<()> {
    manager.install(ID, &mut |_| {}, &|| false)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn install_unpacks_only_the_model_and_tokens_and_lists_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = full_archive();
    let manager = manager(dir.path(), bytes.clone(), entry(&bytes, b"a 1\n"));

    install(&manager).unwrap();

    let installed = dir.path().join("stt").join(ID);
    assert_eq!(
        names_in(&installed),
        ["model.int8.onnx", "tokens.txt", "voice.json"]
    );
    assert_eq!(
        std::fs::read(installed.join("tokens.txt")).unwrap(),
        b"a 1\n"
    );
    assert_eq!(
        std::fs::read(installed.join("model.int8.onnx")).unwrap(),
        model()
    );
    let keys: Vec<String> = manager
        .installed()
        .unwrap()
        .into_iter()
        .map(|voice| voice.key)
        .collect();
    assert_eq!(keys, [ID]);
}

#[test]
fn progress_ends_at_the_archive_size() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = full_archive();
    let manager = manager(dir.path(), bytes.clone(), entry(&bytes, b"a 1\n"));
    let mut last = None;

    manager
        .install(ID, &mut |progress| last = Some(progress), &|| false)
        .unwrap();

    let size = bytes.len() as u64;
    assert_eq!(
        last.map(|progress| (progress.done, progress.total)),
        Some((size, size))
    );
}

#[test]
fn a_member_with_the_wrong_digest_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = full_archive();
    let manager = manager(dir.path(), bytes.clone(), entry(&bytes, b"other tokens"));

    let error = install(&manager).unwrap_err();

    assert!(
        matches!(&error, VoiceError::DigestMismatch(path) if path.ends_with("tokens.txt")),
        "{error:?}"
    );
    assert_eq!(manager.installed().unwrap(), []);
}

#[test]
fn an_archive_without_a_member_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = archive(&[("tiny/model.int8.onnx", &model())]);
    let manager = manager(dir.path(), bytes.clone(), entry(&bytes, b"a 1\n"));

    let error = install(&manager).unwrap_err();

    assert!(
        matches!(&error, VoiceError::Io(path, std::io::ErrorKind::NotFound) if path.ends_with("tokens.txt")),
        "{error:?}"
    );
    assert_eq!(manager.installed().unwrap(), []);
}

#[test]
fn cancelling_while_unpacking_stops_before_commit() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = full_archive();
    let manager = manager(dir.path(), bytes.clone(), entry(&bytes, b"a 1\n"));
    let downloaded = dir.path().join(".staging/stt").join(ID).join(ARCHIVE);
    let seen = Cell::new(false);

    let result = manager.install(ID, &mut |_| {}, &|| {
        seen.set(seen.get() || downloaded.is_file());
        seen.get()
    });

    assert_eq!(result, Err(VoiceError::Cancelled));
    assert_eq!(manager.installed().unwrap(), []);
}

#[test]
fn model_ids_that_differ_only_in_case_are_rejected() {
    let bytes = full_archive();
    let upper = ModelEntry {
        id: "Tiny-Model",
        ..entry(&bytes, b"a 1\n")
    };
    let lower = ModelEntry {
        id: "tiny-model",
        ..entry(&bytes, b"a 1\n")
    };

    let result = Catalogue::speech_models(&[upper, lower]);

    assert!(
        matches!(&result, Err(VoiceError::CatalogueParse(reason)) if reason.contains("collides")),
        "{result:?}"
    );
}

#[test]
fn cancelling_after_the_members_are_verified_keeps_the_archive() {
    let bytes = full_archive();
    let calls = Cell::new(0usize);
    let dir = tempfile::tempdir().unwrap();
    let counting = manager(dir.path(), bytes.clone(), entry(&bytes, b"a 1\n"));
    counting
        .install(ID, &mut |_| {}, &|| {
            calls.set(calls.get() + 1);
            false
        })
        .unwrap();

    let last = calls.get();
    let again = tempfile::tempdir().unwrap();
    let cancelling = manager(again.path(), bytes.clone(), entry(&bytes, b"a 1\n"));
    let archive = again.path().join(".staging/stt").join(ID).join(ARCHIVE);
    let seen = Cell::new(0usize);
    let kept = Cell::new(true);
    let result = cancelling.install(ID, &mut |_| {}, &|| {
        seen.set(seen.get() + 1);
        let cancel = seen.get() >= last;
        kept.set(kept.get() && (archive.is_file() || !cancel));
        cancel
    });

    assert_eq!(result, Err(VoiceError::Cancelled));
    assert!(kept.get());
    assert_eq!(cancelling.installed().unwrap(), []);
}

#[test]
fn the_speech_model_type_has_a_built_in_catalogue_and_needs_no_network() {
    let dir = tempfile::tempdir().unwrap();
    let requested = Arc::new(Mutex::new(Vec::new()));
    let serve = Serve {
        archive: Vec::new(),
        requested: Arc::clone(&requested),
    };
    let manager = VoiceManager::new(config(dir.path(), ""), serve).unwrap();

    assert_eq!(manager.fetch_catalogue(), Ok(CATALOGUE.len()));
    assert_eq!(manager.load_cached_catalogue(), Ok(CATALOGUE.len()));
    let keys: Vec<String> = manager
        .list(None)
        .unwrap()
        .into_iter()
        .map(|voice| voice.key)
        .collect();
    let mut expected: Vec<&str> = CATALOGUE.iter().map(|entry| entry.id).collect();
    expected.sort_unstable();
    assert_eq!(keys, expected);
    assert_eq!(requested.lock().unwrap().as_slice(), [] as [String; 0]);
}

#[test]
fn an_empty_base_url_downloads_each_model_from_its_upstream_release() {
    let default = &CATALOGUE[0];
    let dir = tempfile::tempdir().unwrap();
    let requested = Arc::new(Mutex::new(Vec::new()));
    let serve = Serve {
        archive: b"not the real archive".to_vec(),
        requested: Arc::clone(&requested),
    };
    let manager = VoiceManager::new(config(dir.path(), ""), serve).unwrap();

    let result = manager.install(default.id, &mut |_| {}, &|| false);

    assert!(matches!(result, Err(VoiceError::Network(_))), "{result:?}");
    assert_eq!(requested.lock().unwrap().as_slice(), [default.archive_url]);
}
