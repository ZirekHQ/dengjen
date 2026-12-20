//! The voices folder on disk: locks, the install swap, removal, the inventory and the list cache
//! (RULE-085, RULE-100, RULE-159, RULE-160, RULE-240).

use crate::catalogue::{Voice, SIDECAR};
use crate::digest::sha256_hex;
use crate::durable::{sync_contents, sync_dir, sync_file};
use crate::error::{io_at, not_found, VoiceError, VoiceResult};
use crate::layout::{installed_config_path, model_type_dir, voice_dir};
use crate::validate::{file_name, validate_key};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

const STAGING: &str = ".staging";
const LOCKS: &str = ".locks";
const OLD: &str = ".old";
const TRASH: &str = ".trash";
const CACHE: &str = ".catalogue";
const CACHE_LOCK: &str = ".catalogue.lock";

#[derive(Serialize, Deserialize)]
struct Sidecar {
    model_type: String,
    name: String,
    language: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    files: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstalledVoice {
    pub key: String,
    pub model_type: String,
    pub name: String,
    pub language: String,
    pub description: String,
}

impl Sidecar {
    fn into_installed(self, key: String) -> InstalledVoice {
        InstalledVoice {
            key,
            model_type: self.model_type,
            name: self.name,
            language: self.language,
            description: self.description,
        }
    }
}

/// One scan of the installed voices, keyed so that no voice appears in both lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inventory {
    pub installed: Vec<InstalledVoice>,
    pub damaged: Vec<String>,
}

fn remove_dir_if_exists(path: &Path) -> VoiceResult<()> {
    match fs::remove_dir_all(path) {
        Err(error) if !not_found(&error) => Err(VoiceError::io(path, &error)),
        _ => Ok(()),
    }
}

fn rename_if_exists(from: &Path, to: &Path) -> VoiceResult<bool> {
    match fs::rename(from, to) {
        Ok(()) => Ok(true),
        Err(error) if not_found(&error) => Ok(false),
        Err(error) => Err(VoiceError::io(from, &error)),
    }
}

fn read_dir_if_exists(dir: &Path) -> VoiceResult<Option<fs::ReadDir>> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(Some(entries)),
        Err(error) if not_found(&error) => Ok(None),
        Err(error) => Err(VoiceError::io(dir, &error)),
    }
}

fn create_dir(dir: &Path) -> VoiceResult<()> {
    fs::create_dir_all(dir).map_err(io_at(dir))
}

/// Moves `staging` to `target` and any previous voice to `old`, or restores the previous voice.
fn swap_in(staging: &Path, target: &Path, old: &Path) -> VoiceResult<()> {
    remove_dir_if_exists(old)?;
    let had_previous = rename_if_exists(target, old)?;
    if let Err(error) = fs::rename(staging, target) {
        if had_previous {
            fs::rename(old, target).map_err(io_at(old))?;
        }
        return Err(VoiceError::io(staging, &error));
    }
    Ok(())
}

/// Undoes `swap_in`. When the new voice cannot move back, it stays installed: it is complete.
fn swap_back(staging: &Path, target: &Path, old: &Path) -> VoiceResult<()> {
    fs::rename(target, staging).map_err(io_at(target))?;
    rename_if_exists(old, target).map(|_| ())
}

fn open_lock_file(path: &Path) -> VoiceResult<fs::File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(io_at(path))
}

fn lock_error(key: &str, path: &Path, error: &io::Error) -> VoiceError {
    match error.kind() {
        io::ErrorKind::WouldBlock => VoiceError::Busy(key.to_owned()),
        _ => VoiceError::io(path, error),
    }
}

/// The voices of one model type under one voices folder.
#[derive(Debug, Clone)]
pub(crate) struct Store {
    root: PathBuf,
    model_type: String,
}

impl Store {
    pub(crate) fn new(root: PathBuf, model_type: &str) -> VoiceResult<Self> {
        let model_type = validate_key(model_type)?.to_owned();
        Ok(Self { root, model_type })
    }

    fn voices_dir(&self) -> PathBuf {
        model_type_dir(&self.root, &self.model_type)
    }

    fn install_dir(&self, key: &str) -> PathBuf {
        voice_dir(&self.root, &self.model_type, key)
    }

    fn work_dir(&self, area: &str) -> PathBuf {
        self.root.join(area).join(&self.model_type)
    }

    pub(crate) fn staging_dir(&self, key: &str) -> PathBuf {
        self.work_dir(STAGING).join(key)
    }

    fn old_dir(&self, key: &str) -> PathBuf {
        self.work_dir(OLD).join(key)
    }

    fn open_lock(&self, key: &str) -> VoiceResult<(PathBuf, fs::File)> {
        let dir = self.work_dir(LOCKS);
        create_dir(&dir)?;
        let path = dir.join(format!("{key}.lock"));
        let file = open_lock_file(&path)?;
        Ok((path, file))
    }

    /// Runs `action` as the only change to `key` across processes, after finishing an install
    /// that a crash cut short. It never waits: a held lock gives [`VoiceError::Busy`].
    pub(crate) fn with_lock<T>(
        &self,
        key: &str,
        action: impl FnOnce() -> VoiceResult<T>,
    ) -> VoiceResult<T> {
        validate_key(key)?;
        let (path, file) = self.open_lock(key)?;
        let mut lock = fd_lock::RwLock::new(file);
        let _held = lock
            .try_write()
            .map_err(|error| lock_error(key, &path, &error))?;
        self.recover(key)?;
        action()
    }

    /// Puts the previous voice back when a crash hit between the two renames of the swap.
    fn recover(&self, key: &str) -> VoiceResult<()> {
        let (target, old) = (self.install_dir(key), self.old_dir(key));
        if target.exists() || !old.exists() {
            return Ok(());
        }
        create_dir(&self.voices_dir())?;
        fs::rename(&old, &target).map_err(io_at(&old))
    }

    pub(crate) fn write_sidecar(&self, dir: &Path, voice: &Voice) -> VoiceResult<()> {
        let path = dir.join(SIDECAR);
        let files = voice
            .files
            .iter()
            .map(|file| file_name(&file.path).map(str::to_owned))
            .collect::<VoiceResult<Vec<_>>>()?;
        let sidecar = Sidecar {
            model_type: self.model_type.clone(),
            name: voice.name.clone(),
            language: voice.language.code.clone(),
            description: String::new(),
            files: Some(files),
        };
        let bytes = serde_json::to_vec_pretty(&sidecar)
            .map_err(|_| VoiceError::Io(path.clone(), io::ErrorKind::InvalidData))?;
        fs::write(&path, bytes).map_err(io_at(&path))
    }

    /// Replaces the installed voice with the staged one. The staged files reach the disk before
    /// the swap, and the swap reaches the disk before the previous voice is deleted. An error
    /// leaves the previous voice installed, unless that voice cannot be moved back.
    pub(crate) fn commit(&self, key: &str) -> VoiceResult<()> {
        sync_contents(&self.staging_dir(key))?;
        create_dir(&self.voices_dir())?;
        create_dir(&self.work_dir(OLD))?;
        sync_dir(&self.root.join(OLD))?;
        sync_dir(&self.root)?;
        self.swap(key)?;
        // The next commit or removal of that key deletes a leftover; the voice is already in place.
        let _ = remove_dir_if_exists(&self.old_dir(key));
        Ok(())
    }

    fn swap(&self, key: &str) -> VoiceResult<()> {
        let (staging, old) = (self.staging_dir(key), self.old_dir(key));
        let target = self.install_dir(key);
        swap_in(&staging, &target, &old)?;
        let synced = sync_dir(&self.voices_dir()).and_then(|()| sync_dir(&self.work_dir(OLD)));
        if synced.is_err() {
            if let Err(error) = swap_back(&staging, &target, &old) {
                log::warn!("cannot put the previous voice {key} back: {error}");
            }
        }
        synced
    }

    fn read_sidecar(&self, key: &str) -> Option<Sidecar> {
        validate_key(key).ok()?;
        let bytes = fs::read(self.install_dir(key).join(SIDECAR)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// A sidecar without a file list predates it, so the layout's config and model are required.
    fn has_all_expected_files(&self, key: &str, sidecar: &Sidecar) -> bool {
        let Some(files) = &sidecar.files else {
            return installed_config_path(&self.root, &self.model_type, key).is_some();
        };
        let dir = self.install_dir(key);
        files
            .iter()
            .all(|name| file_name(name) == Ok(name.as_str()) && dir.join(name).is_file())
    }

    fn installed_keys(&self) -> VoiceResult<Vec<String>> {
        let dir = self.voices_dir();
        let mut keys = read_dir_if_exists(&dir)?
            .into_iter()
            .flatten()
            .map(|entry| {
                entry
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .map_err(io_at(&dir))
            })
            .collect::<VoiceResult<Vec<_>>>()?;
        keys.sort();
        Ok(keys)
    }

    /// Classifies every voice with a readable `voice.json` as installed or damaged, never both.
    /// A damaged voice has an expected file that is missing or has an unsafe name. Both lists are
    /// sorted by key.
    pub(crate) fn inventory(&self) -> VoiceResult<Inventory> {
        let mut inventory = Inventory::default();
        for key in self.installed_keys()? {
            match self.read_sidecar(&key) {
                Some(sidecar) if self.has_all_expected_files(&key, &sidecar) => {
                    inventory.installed.push(sidecar.into_installed(key));
                }
                Some(_) => inventory.damaged.push(key),
                None => {}
            }
        }
        Ok(inventory)
    }

    pub(crate) fn remove(&self, key: &str) -> VoiceResult<()> {
        self.with_lock(key, || {
            let trash = self.work_dir(TRASH).join(key);
            create_dir(&self.work_dir(TRASH))?;
            remove_dir_if_exists(&trash)?;
            remove_dir_if_exists(&self.old_dir(key))?;
            rename_if_exists(&self.install_dir(key), &trash)?
                .then_some(())
                .ok_or_else(|| VoiceError::NotInstalled(key.to_owned()))?;
            // The next removal of that key deletes a leftover.
            let _ = remove_dir_if_exists(&trash);
            Ok(())
        })
    }

    fn cache_path(&self, url: &str) -> PathBuf {
        let name = format!("{}.json", sha256_hex(url.as_bytes()));
        self.root.join(CACHE).join(name)
    }

    /// Runs `action` as the only reader and writer of the cached lists across processes. It waits
    /// for its turn, so `action` must not use the network.
    pub(crate) fn with_cache_lock<T>(
        &self,
        action: impl FnOnce() -> VoiceResult<T>,
    ) -> VoiceResult<T> {
        create_dir(&self.root)?;
        let path = self.root.join(CACHE_LOCK);
        let mut lock = fd_lock::RwLock::new(open_lock_file(&path)?);
        let _held = lock.write().map_err(io_at(&path))?;
        action()
    }

    pub(crate) fn write_cache(&self, url: &str, bytes: &[u8]) -> VoiceResult<()> {
        let dir = self.root.join(CACHE);
        create_dir(&dir)?;
        let path = self.cache_path(url);
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, bytes).map_err(io_at(&temporary))?;
        sync_file(&temporary)?;
        fs::rename(&temporary, &path).map_err(io_at(&path))?;
        // The new list is in place: without these flushes a power cut can only bring back the old one.
        let _ = sync_dir(&dir).and_then(|()| sync_dir(&self.root));
        Ok(())
    }

    pub(crate) fn read_cache(&self, url: &str) -> VoiceResult<Option<Vec<u8>>> {
        let path = self.cache_path(url);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if not_found(&error) => Ok(None),
            Err(error) => Err(VoiceError::io(&path, &error)),
        }
    }
}
