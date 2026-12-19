//! Shared fixtures: an in-memory `Transport`, SHA-256 only catalogues and path helpers.
#![allow(dead_code)] // each test file uses a different subset of these helpers

use dengjen_voices::{Config, Response, Transport, VoiceManager, VoiceResult};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub const CATALOGUE_URL: &str = "https://cat.test/voices.json";
pub const FILES: &str = "https://files.test";
pub const KEY: &str = "ku_TR-x-medium";
pub const ONNX_NAME: &str = "ku_TR-x-medium.onnx";
pub const JSON_NAME: &str = "ku_TR-x-medium.onnx.json";
pub const CARD_NAME: &str = "MODEL_CARD";
pub const ONNX_URL: &str = "https://files.test/ku/x/ku_TR-x-medium.onnx";
pub const JSON_URL: &str = "https://files.test/ku/x/ku_TR-x-medium.onnx.json";
pub const CARD_URL: &str = "https://files.test/ku/x/MODEL_CARD";
pub const CHUNK: u64 = 64 * 1024;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

pub struct Fixture {
    pub onnx: Vec<u8>,
    pub json: Vec<u8>,
    pub card: Vec<u8>,
}

impl Fixture {
    pub fn new() -> Self {
        Self {
            onnx: (0..200 * 1024).map(|i| (i % 251) as u8).collect(),
            json: b"{\"audio\":{}}".to_vec(),
            card: b"abc".to_vec(),
        }
    }

    pub fn total(&self) -> u64 {
        (self.onnx.len() + self.json.len() + self.card.len()) as u64
    }

    pub fn catalogue_json(&self) -> Vec<u8> {
        catalogue_json(
            KEY,
            &[
                ("ku/x/ku_TR-x-medium.onnx", &self.onnx),
                ("ku/x/ku_TR-x-medium.onnx.json", &self.json),
                ("ku/x/MODEL_CARD", &self.card),
            ],
        )
    }
}

pub fn file_entry(data: &[u8]) -> Value {
    json!({"size_bytes": data.len(), "sha256_digest": sha256_hex(data)})
}

pub fn catalogue_json(key: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let files: serde_json::Map<String, Value> = files
        .iter()
        .map(|(path, data)| ((*path).to_owned(), file_entry(data)))
        .collect();
    serde_json::to_vec(&json!({
        key: {
            "key": key, "name": "x", "quality": "medium", "num_speakers": 1,
            "language": {"code": "ku_TR", "family": "ku"},
            "files": files
        }
    }))
    .unwrap()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Honour,
    Ignore,
    Reject,
    Wrong206,
}

#[derive(Default)]
pub struct State {
    pub files: Mutex<HashMap<String, Vec<u8>>>,
    pub mode: Mutex<Mode>,
    pub cut: Mutex<Option<usize>>,
    pub status: Mutex<HashMap<String, u16>>,
    pub endless: Mutex<Option<(String, Arc<AtomicUsize>)>>,
    pub log: Mutex<Vec<(String, Option<u64>)>>,
}

impl State {
    pub fn put(&self, url: &str, data: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(url.to_owned(), data.to_vec());
    }

    pub fn set_status(&self, url: &str, status: Option<u16>) {
        let mut map = self.status.lock().unwrap();
        match status {
            Some(code) => map.insert(url.to_owned(), code),
            None => map.remove(url),
        };
    }

    pub fn set_mode(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    pub fn set_cut(&self, cut: Option<usize>) {
        *self.cut.lock().unwrap() = cut;
    }

    pub fn requests(&self) -> Vec<(String, Option<u64>)> {
        self.log.lock().unwrap().clone()
    }

    pub fn ranges_for(&self, url: &str) -> Vec<Option<u64>> {
        self.requests()
            .into_iter()
            .filter(|(requested, _)| requested == url)
            .map(|(_, range)| range)
            .collect()
    }

    pub fn file_requests(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .map(|(url, _)| url)
            .filter(|url| url != CATALOGUE_URL)
            .collect()
    }
}

pub struct Fake(pub Arc<State>);

struct Endless(Arc<AtomicUsize>);

impl Read for Endless {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        buf.fill(1);
        self.0.fetch_add(buf.len(), Ordering::SeqCst);
        Ok(buf.len())
    }
}

pub fn reply(status: u16, body: Vec<u8>) -> Response {
    Response {
        status,
        content_range_total: None,
        body: Box::new(Cursor::new(body)),
    }
}

impl Fake {
    pub fn empty() -> (Self, Arc<State>) {
        let state = Arc::new(State::default());
        (Self(Arc::clone(&state)), state)
    }

    pub fn serving(fixture: &Fixture) -> (Self, Arc<State>) {
        let (fake, state) = Self::empty();
        state.put(CATALOGUE_URL, &fixture.catalogue_json());
        state.put(ONNX_URL, &fixture.onnx);
        state.put(JSON_URL, &fixture.json);
        state.put(CARD_URL, &fixture.card);
        (fake, state)
    }
}

impl Transport for Fake {
    fn get(&self, url: &str, range_from: Option<u64>) -> VoiceResult<Response> {
        let state = &self.0;
        state.log.lock().unwrap().push((url.to_owned(), range_from));
        if let Some(code) = state.status.lock().unwrap().get(url) {
            return Ok(reply(*code, Vec::new()));
        }
        if let Some((target, counter)) = state.endless.lock().unwrap().as_ref() {
            if target == url {
                return Ok(Response {
                    status: 200,
                    content_range_total: None,
                    body: Box::new(Endless(Arc::clone(counter))),
                });
            }
        }
        let Some(data) = state.files.lock().unwrap().get(url).cloned() else {
            return Ok(reply(404, Vec::new()));
        };
        let cut = *state.cut.lock().unwrap();
        let served = |bytes: &[u8]| match cut {
            Some(limit) if bytes.len() > limit => bytes[..limit].to_vec(),
            _ => bytes.to_vec(),
        };
        let mode = *state.mode.lock().unwrap();
        Ok(match (range_from, mode) {
            (Some(from), Mode::Honour) => {
                reply(206, served(data.get(from as usize..).unwrap_or_default()))
            }
            (Some(_), Mode::Reject) => reply(416, Vec::new()),
            (Some(from), Mode::Wrong206) => {
                reply(206, vec![0; data.len().saturating_sub(from as usize)])
            }
            _ => reply(200, served(&data)),
        })
    }
}

pub fn config(dir: &Path) -> Config {
    Config {
        voices_dir: dir.to_path_buf(),
        model_type: "piper".into(),
        catalogue_url: CATALOGUE_URL.into(),
        files_base_url: FILES.into(),
    }
}

pub fn manager<T: Transport>(dir: &Path, transport: T) -> VoiceManager<T> {
    VoiceManager::new(config(dir), transport).unwrap()
}

pub fn ready(dir: &Path, fake: Fake) -> VoiceManager<Fake> {
    let manager = manager(dir, fake);
    assert_eq!(manager.fetch_catalogue(), Ok(1));
    manager
}

pub fn install<T: Transport>(manager: &VoiceManager<T>) -> VoiceResult<()> {
    manager.install(KEY, &mut |_| {}, &|| false)
}

pub fn installed_dir(dir: &Path) -> PathBuf {
    dir.join("piper").join(KEY)
}

pub fn staging_dir(dir: &Path) -> PathBuf {
    dir.join(".staging").join("piper").join(KEY)
}

pub fn old_dir(dir: &Path) -> PathBuf {
    dir.join(".old").join("piper").join(KEY)
}

pub fn part_path(dir: &Path, name: &str, whole: &[u8]) -> PathBuf {
    let prefix = &sha256_hex(whole)[..16];
    staging_dir(dir).join(format!("{name}.{prefix}.part"))
}

pub fn write_at(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

pub fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
