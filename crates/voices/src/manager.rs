//! The public entry point: lists, installs and removes the voices of one model type.

use crate::archive::unpack;
use crate::catalogue::{Catalogue, Voice};
use crate::digest::Digest;
use crate::download::{discard_link, prune_staging, Downloader};
use crate::error::{io_at, not_cancelled, VoiceError, VoiceResult};
use crate::layout::PIPER_CATALOGUE_URL;
pub use crate::progress::Progress;
use crate::progress::Reporter;
use crate::signature::TrustedKeys;
use crate::source::Source;
use crate::speech::{built_in, Packed, STT_FILES_BASE_URL, STT_MODEL_TYPE};
use crate::store::{InstalledVoice, Inventory, Store};
use crate::transport::Transport;
use crate::validate::validate_key;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Has no effect: every installed file needs a SHA-256 digest.
#[deprecated(note = "every installed file needs a SHA-256 digest; the variable has no effect")]
pub const REQUIRE_SHA256_VAR: &str = "DENGJEN_REQUIRE_SHA256";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub voices_dir: PathBuf,
    pub model_type: String,
    /// The address of the voice list. [`PIPER_CATALOGUE_URL`] needs a valid signature; a list
    /// from any other address is used as it is.
    pub catalogue_url: String,
    pub files_base_url: String,
}

impl Config {
    fn is_speech(&self) -> bool {
        self.model_type == STT_MODEL_TYPE
    }

    fn with_speech_defaults(mut self) -> Self {
        if self.is_speech() && self.files_base_url.is_empty() {
            self.files_base_url = STT_FILES_BASE_URL.to_owned();
        }
        self
    }
}

/// Refuses a voice with a file that only an MD5 digest protects (RULE-239).
fn require_sha256(voice: &Voice) -> VoiceResult<()> {
    let weak = voice
        .files
        .iter()
        .find(|file| matches!(file.digest, Digest::Md5(_)));
    match weak {
        Some(file) => Err(VoiceError::CatalogueParse(format!(
            "{} has no SHA-256 digest; the list at {PIPER_CATALOGUE_URL} has one for every file",
            file.path
        ))),
        None => Ok(()),
    }
}

fn require_supported_phoneme_type(voice: &Voice) -> VoiceResult<()> {
    match voice.unsupported_phoneme_type() {
        Some(phoneme_type) => Err(VoiceError::UnsupportedPhonemeType {
            key: voice.key.clone(),
            phoneme_type: phoneme_type.to_owned(),
        }),
        None => Ok(()),
    }
}

pub struct VoiceManager<T: Transport> {
    config: Config,
    store: Store,
    transport: T,
    keys: TrustedKeys,
    catalogue: Mutex<Option<Catalogue>>,
}

impl<T: Transport> VoiceManager<T> {
    /// The [`STT_MODEL_TYPE`] manager starts with the built-in speech model catalogue, never
    /// reads `catalogue_url`, and takes an empty `files_base_url` as [`STT_FILES_BASE_URL`].
    pub fn new(config: Config, transport: T) -> VoiceResult<Self> {
        Self::trusting(TrustedKeys::shipped(), config, transport)
    }

    fn trusting(keys: TrustedKeys, config: Config, transport: T) -> VoiceResult<Self> {
        let store = Store::new(config.voices_dir.clone(), &config.model_type)?;
        let catalogue = config.is_speech().then(built_in).transpose()?;
        Ok(Self {
            config: config.with_speech_defaults(),
            store,
            transport,
            keys,
            catalogue: Mutex::new(catalogue),
        })
    }

    /// Returns the manager unchanged: every file always needs a SHA-256 digest.
    #[must_use]
    #[deprecated(note = "every installed file needs a SHA-256 digest; the call has no effect")]
    pub fn requiring_sha256(self, _required: bool) -> Self {
        self
    }

    fn slot(&self) -> MutexGuard<'_, Option<Catalogue>> {
        self.catalogue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_catalogue(&self, catalogue: Catalogue) {
        *self.slot() = Some(catalogue);
    }

    fn built_in_count(&self) -> Option<VoiceResult<usize>> {
        self.config.is_speech().then(|| {
            self.slot()
                .as_ref()
                .map(Catalogue::len)
                .ok_or(VoiceError::NoCatalogue)
        })
    }

    fn source(&self) -> VoiceResult<Source<'_>> {
        Source::new(&self.config.catalogue_url, &self.keys)
    }

    /// Downloads the voice list, caches it and returns its number of voices. A failure keeps the
    /// list in use and the cached one. An official list older than the cached one is a failure.
    pub fn fetch_catalogue(&self) -> VoiceResult<usize> {
        if let Some(count) = self.built_in_count() {
            return count;
        }
        let source = self.source()?;
        let fetched = source.fetch(&self.transport)?;
        let catalogue = Catalogue::from_slice(&fetched.list)?;
        self.store.with_cache_lock(|| {
            source.refuse_older(&fetched, || self.store.read_cache(source.url))?;
            self.store.write_cache(source.url, &fetched.cached)?;
            Ok(self.adopt(catalogue))
        })
    }

    /// Uses the list of the last [`Self::fetch_catalogue`] without a request.
    pub fn load_cached_catalogue(&self) -> VoiceResult<usize> {
        if let Some(count) = self.built_in_count() {
            return count;
        }
        let source = self.source()?;
        // Held while reading, so a newer list that a fetch adopts meanwhile is never replaced.
        let mut slot = self.slot();
        let cached = self.store.read_cache(source.url)?;
        let list = source.open_cached(cached.ok_or(VoiceError::NoCatalogue)?)?;
        Ok(slot.insert(Catalogue::from_slice(&list)?).len())
    }

    fn adopt(&self, catalogue: Catalogue) -> usize {
        let count = catalogue.len();
        self.set_catalogue(catalogue);
        count
    }

    pub fn list(&self, language: Option<&str>) -> VoiceResult<Vec<Voice>> {
        let slot = self.slot();
        let catalogue = slot.as_ref().ok_or(VoiceError::NoCatalogue)?;
        Ok(catalogue
            .by_language(language)
            .into_iter()
            .cloned()
            .collect())
    }

    /// Installed and damaged voices from one scan; use it when both lists are shown together.
    pub fn inventory(&self) -> VoiceResult<Inventory> {
        self.store.inventory()
    }

    pub fn installed(&self) -> VoiceResult<Vec<InstalledVoice>> {
        self.inventory().map(|inventory| inventory.installed)
    }

    /// Voices whose `voice.json` is present but whose files are not all there. Installing the
    /// voice again repairs it.
    pub fn damaged(&self) -> VoiceResult<Vec<String>> {
        self.inventory().map(|inventory| inventory.damaged)
    }

    pub fn remove(&self, key: &str) -> VoiceResult<()> {
        self.store.remove(key)
    }

    fn voice(&self, key: &str) -> VoiceResult<(Voice, Option<Packed>)> {
        let slot = self.slot();
        let catalogue = slot.as_ref().ok_or(VoiceError::NoCatalogue)?;
        catalogue
            .get(key)
            .map(|voice| (voice.clone(), catalogue.packed(key).cloned()))
            .ok_or_else(|| VoiceError::UnknownVoice(key.to_owned()))
    }

    /// Downloads, checks and installs the voice `key` of the list in use. A failed or cancelled
    /// install keeps the voice that was there, and the next call resumes the download.
    pub fn install(
        &self,
        key: &str,
        on_progress: &mut dyn FnMut(Progress),
        cancelled: &dyn Fn() -> bool,
    ) -> VoiceResult<()> {
        let (voice, packed) = self.voice(validate_key(key)?)?;
        require_sha256(&voice)?;
        require_supported_phoneme_type(&voice)?;
        self.store.with_lock(key, || {
            let staging = self.stage(&voice, on_progress, cancelled)?;
            let installed = match &packed {
                Some(packed) => unpack(&staging, &voice, packed, cancelled)?,
                None => voice,
            };
            self.store.write_sidecar(&staging, &installed)?;
            // An unpacked archive is gone, so a cancel from here on would cost a new download.
            if packed.is_none() {
                not_cancelled(cancelled)?;
            }
            self.store.commit(key)
        })
    }

    fn stage(
        &self,
        voice: &Voice,
        on_progress: &mut dyn FnMut(Progress),
        cancelled: &dyn Fn() -> bool,
    ) -> VoiceResult<PathBuf> {
        let staging = self.store.staging_dir(&voice.key);
        discard_link(&staging)?;
        fs::create_dir_all(&staging).map_err(io_at(&staging))?;
        prune_staging(&staging, &voice.files)?;
        let mut downloader = Downloader {
            transport: &self.transport,
            files_base_url: &self.config.files_base_url,
            reporter: Reporter::new(voice.total_bytes(), on_progress),
            cancelled,
        };
        voice
            .files
            .iter()
            .try_for_each(|file| downloader.fetch(&staging, file))?;
        downloader.reporter.report();
        Ok(staging)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signature::tests::{key_pair, sign, sign_with_comment, trusting};
    use crate::source::MAX_SIGNATURE_BYTES;
    use crate::transport::Response;
    use minisign::KeyPair;
    use std::collections::HashMap;
    use std::path::Path;

    const SIGNATURE_URL: &str = "https://github.com/ZirekHQ/dengjen-voices-catalogue/releases/latest/download/voices.json.minisig";
    const OLD_URL: &str = "https://huggingface.co/rhasspy/piper-voices/raw/main/voices.json";

    /// Answers each address with its replies in turn, then with the last one again.
    #[derive(Default)]
    struct Replies {
        bodies: HashMap<String, Vec<Vec<u8>>>,
        log: Mutex<Vec<String>>,
    }

    impl Transport for &Replies {
        fn get(&self, url: &str, _range_from: Option<u64>) -> VoiceResult<Response> {
            let mut log = self.log.lock().unwrap();
            let seen = log.iter().filter(|asked| *asked == url).count();
            log.push(url.to_owned());
            let body = self
                .bodies
                .get(url)
                .and_then(|bodies| bodies.get(seen).or(bodies.last()));
            Ok(Response {
                status: if body.is_some() { 200 } else { 404 },
                content_range_total: None,
                body: Box::new(std::io::Cursor::new(body.cloned().unwrap_or_default())),
            })
        }
    }

    fn replies(lists: &[&[u8]], signatures: &[Vec<u8>]) -> Replies {
        let lists = lists.iter().map(|list| list.to_vec()).collect();
        Replies {
            bodies: HashMap::from([
                (PIPER_CATALOGUE_URL.to_owned(), lists),
                (SIGNATURE_URL.to_owned(), signatures.to_vec()),
            ]),
            log: Mutex::default(),
        }
    }

    fn list(key: &str) -> Vec<u8> {
        let digest = "0".repeat(64);
        format!(
            r#"{{"{key}":{{"key":"{key}","name":"x","quality":"medium","language":{{"code":"ku_TR"}},
            "files":{{"a.onnx":{{"size_bytes":1,"sha256_digest":"{digest}"}}}}}}}}"#
        )
        .into_bytes()
    }

    fn official<'a>(dir: &Path, pair: &KeyPair, web: &'a Replies) -> VoiceManager<&'a Replies> {
        at(PIPER_CATALOGUE_URL, dir, pair, web)
    }

    fn at<'a>(
        url: &str,
        dir: &Path,
        pair: &KeyPair,
        web: &'a Replies,
    ) -> VoiceManager<&'a Replies> {
        let config = Config {
            voices_dir: dir.to_path_buf(),
            model_type: "piper".into(),
            catalogue_url: url.into(),
            files_base_url: String::new(),
        };
        VoiceManager::trusting(trusting(&[pair]), config, web).unwrap()
    }

    fn assert_unsigned(result: VoiceResult<usize>) {
        let expected = format!("{PIPER_CATALOGUE_URL} has no valid signature");
        assert_eq!(result, Err(VoiceError::CatalogueParse(expected)));
    }

    #[test]
    fn sec003_a_signed_official_list_is_used_and_cached() {
        let (dir, pair, list) = (tempfile::tempdir().unwrap(), key_pair(), list("ku"));
        let web = replies(&[&list], &[sign(&pair, &list)]);
        assert_eq!(official(dir.path(), &pair, &web).fetch_catalogue(), Ok(1));
        assert_eq!(
            *web.log.lock().unwrap(),
            [PIPER_CATALOGUE_URL, SIGNATURE_URL]
        );

        let offline = Replies::default();
        let later = official(dir.path(), &pair, &offline);
        assert_eq!(later.load_cached_catalogue(), Ok(1));
        assert_eq!(later.list(None).unwrap()[0].key, "ku");
        assert!(offline.log.lock().unwrap().is_empty());
    }

    #[test]
    fn sec003_a_list_signed_by_another_key_is_refused_after_one_more_try() {
        let (dir, list) = (tempfile::tempdir().unwrap(), list("ku"));
        let web = replies(&[&list], &[sign(&key_pair(), &list)]);
        let manager = official(dir.path(), &key_pair(), &web);
        assert_unsigned(manager.fetch_catalogue());
        assert_eq!(web.log.lock().unwrap().len(), 4);
        assert_eq!(manager.list(None), Err(VoiceError::NoCatalogue));
        assert_eq!(
            manager.load_cached_catalogue(),
            Err(VoiceError::NoCatalogue)
        );
    }

    #[test]
    fn sec003_a_list_published_during_the_download_is_read_on_the_second_try() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let (old, new) = (list("old"), list("new"));
        let web = replies(&[&old, &new], &[sign(&pair, &new)]);
        let manager = official(dir.path(), &pair, &web);
        assert_eq!(manager.fetch_catalogue(), Ok(1));
        assert_eq!(manager.list(None).unwrap()[0].key, "new");
    }

    #[test]
    fn sec003_a_refused_list_keeps_the_one_in_use_and_the_cached_one() {
        let (dir, pair, good) = (tempfile::tempdir().unwrap(), key_pair(), list("good"));
        let web = replies(&[&good, &list("bad")], &[sign(&pair, &good)]);
        let manager = official(dir.path(), &pair, &web);
        assert_eq!(manager.fetch_catalogue(), Ok(1));
        assert_unsigned(manager.fetch_catalogue());
        assert_eq!(manager.list(None).unwrap()[0].key, "good");
        assert_eq!(manager.load_cached_catalogue(), Ok(1));
        assert_eq!(manager.list(None).unwrap()[0].key, "good");
    }

    fn numbered(pair: &KeyPair, key: &str, version: u64) -> Replies {
        let list = list(key);
        let signature = sign_with_comment(pair, &list, &format!("version:{version}"));
        replies(&[&list], &[signature])
    }

    fn assert_older(result: VoiceResult<usize>) {
        let expected = VoiceError::OlderCatalogue(PIPER_CATALOGUE_URL.into());
        assert_eq!(result, Err(expected));
    }

    #[test]
    fn sec003_an_older_signed_list_is_refused_and_the_newer_one_stays() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let (new, old) = (numbered(&pair, "new", 10), numbered(&pair, "old", 9));
        let before = official(dir.path(), &pair, &new);
        assert_eq!(before.fetch_catalogue(), Ok(1));

        let restarted = official(dir.path(), &pair, &old);
        assert_older(restarted.fetch_catalogue());
        assert_eq!(restarted.list(None), Err(VoiceError::NoCatalogue));
        assert_eq!(restarted.load_cached_catalogue(), Ok(1));
        assert_older(restarted.fetch_catalogue());
        assert_eq!(restarted.list(None).unwrap()[0].key, "new");
    }

    fn cached_bytes(pair: &KeyPair, web: &Replies) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let manager = official(dir.path(), pair, web);
        manager.fetch_catalogue().unwrap();
        let cached = manager.store.read_cache(PIPER_CATALOGUE_URL).unwrap();
        cached.unwrap()
    }

    #[test]
    fn sec003_a_fetch_waits_for_another_one_and_compares_with_its_list() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let newer = cached_bytes(&pair, &numbered(&pair, "new", 10));
        let old = numbered(&pair, "old", 9);
        let manager = official(dir.path(), &pair, &old);
        let other = official(dir.path(), &pair, &old);

        std::thread::scope(|scope| {
            let mut fetch = None;
            let held = other.store.with_cache_lock(|| {
                let running = fetch.insert(scope.spawn(|| manager.fetch_catalogue()));
                while old.log.lock().unwrap().len() < 2 && !running.is_finished() {
                    std::thread::yield_now();
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
                assert!(!running.is_finished(), "the fetch did not wait");
                other.store.write_cache(PIPER_CATALOGUE_URL, &newer)
            });
            assert_eq!(held, Ok(()));
            assert_older(fetch.unwrap().join().unwrap());
        });

        assert_eq!(manager.list(None), Err(VoiceError::NoCatalogue));
        assert_eq!(manager.load_cached_catalogue(), Ok(1));
        assert_eq!(manager.list(None).unwrap()[0].key, "new");
    }

    #[test]
    fn sec003_the_newest_list_wins_when_many_fetches_run_at_once() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let webs = [1, 2, 3, 4, 5, 6, 7, 8].map(|v| (v, numbered(&pair, &format!("v{v}"), v)));
        std::thread::scope(|scope| {
            for (version, web) in &webs {
                let manager = official(dir.path(), &pair, web);
                scope.spawn(move || match manager.fetch_catalogue() {
                    Ok(count) => assert_eq!(count, 1),
                    older => {
                        assert_ne!(*version, 8);
                        assert_older(older);
                    }
                });
            }
        });
        let offline = Replies::default();
        let later = official(dir.path(), &pair, &offline);
        assert_eq!(later.load_cached_catalogue(), Ok(1));
        assert_eq!(later.list(None).unwrap()[0].key, "v8");
    }

    #[test]
    fn sec003_a_list_of_the_same_or_a_higher_version_replaces_the_cached_one() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        for (key, version) in [("a", 9), ("b", 9), ("c", 10)] {
            let web = numbered(&pair, key, version);
            let manager = official(dir.path(), &pair, &web);
            assert_eq!(manager.fetch_catalogue(), Ok(1));
            assert_eq!(manager.load_cached_catalogue(), Ok(1));
            assert_eq!(manager.list(None).unwrap()[0].key, key);
        }
    }

    #[test]
    fn sec003_another_spelling_of_the_official_address_does_not_accept_an_older_list() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let (new, old) = (numbered(&pair, "new", 10), numbered(&pair, "old", 9));
        let before = official(dir.path(), &pair, &new);
        assert_eq!(before.fetch_catalogue(), Ok(1));
        for url in other_spellings(PIPER_CATALOGUE_URL) {
            assert_older(at(&url, dir.path(), &pair, &old).fetch_catalogue());
        }
    }

    #[test]
    fn sec003_a_cached_list_that_no_trusted_key_signed_sets_no_lowest_version() {
        let (dir, stolen, fresh) = (tempfile::tempdir().unwrap(), key_pair(), key_pair());
        let forged = numbered(&stolen, "forged", u64::MAX);
        let before = official(dir.path(), &stolen, &forged);
        assert_eq!(before.fetch_catalogue(), Ok(1));
        let web = numbered(&fresh, "good", 1);
        let updated = official(dir.path(), &fresh, &web);
        assert_eq!(updated.fetch_catalogue(), Ok(1));
    }

    #[test]
    fn sec003_a_signed_list_without_a_version_is_refused() {
        let (dir, pair, list) = (tempfile::tempdir().unwrap(), key_pair(), list("ku"));
        let web = replies(&[&list], &[sign_with_comment(&pair, &list, "list")]);
        let expected = format!("{PIPER_CATALOGUE_URL} is signed without a version");
        assert_eq!(
            official(dir.path(), &pair, &web).fetch_catalogue(),
            Err(VoiceError::CatalogueParse(expected))
        );
    }

    #[cfg(unix)]
    #[test]
    fn sec003_no_other_list_is_adopted_while_the_cached_one_is_read() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let web = numbered(&pair, "ku", 1);
        let manager = official(dir.path(), &pair, &web);
        assert_eq!(manager.fetch_catalogue(), Ok(1));
        let cache = fs::read_dir(dir.path().join(".catalogue")).unwrap();
        let path = cache.map(|entry| entry.unwrap().path()).next().unwrap();
        let cached = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        let mkfifo = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(mkfifo.unwrap().success());

        std::thread::scope(|scope| {
            let loading = scope.spawn(|| manager.load_cached_catalogue());
            // Opening a pipe for writing returns only once the load has opened it for reading.
            let mut pipe = fs::OpenOptions::new().write(true).open(&path).unwrap();
            let slot_is_held = manager.catalogue.try_lock().is_err();
            std::io::Write::write_all(&mut pipe, &cached).unwrap();
            drop(pipe);
            assert_eq!(loading.join().unwrap(), Ok(1));
            assert!(slot_is_held);
        });
    }

    #[test]
    fn sec003_a_missing_signature_is_a_network_error() {
        let (dir, pair) = (tempfile::tempdir().unwrap(), key_pair());
        let web = replies(&[&list("ku")], &[]);
        let expected = VoiceError::Network(format!("HTTP 404 for {SIGNATURE_URL}"));
        let result = official(dir.path(), &pair, &web).fetch_catalogue();
        assert_eq!(result, Err(expected));
    }

    #[test]
    fn sec003_a_signature_over_the_size_limit_is_refused() {
        let (dir, pair, list) = (tempfile::tempdir().unwrap(), key_pair(), list("ku"));
        let mut signature = sign(&pair, &list);
        signature.resize(MAX_SIGNATURE_BYTES + 1, b'\n');
        let web = replies(&[&list], &[signature]);
        assert_unsigned(official(dir.path(), &pair, &web).fetch_catalogue());
    }

    #[test]
    fn sec003_a_changed_cache_file_counts_as_no_list() {
        let (dir, pair, list) = (tempfile::tempdir().unwrap(), key_pair(), list("ku"));
        let web = replies(&[&list], &[sign(&pair, &list)]);
        let manager = official(dir.path(), &pair, &web);
        assert_eq!(manager.fetch_catalogue(), Ok(1));
        let cache = fs::read_dir(dir.path().join(".catalogue")).unwrap();
        let path = cache.map(|entry| entry.unwrap().path()).next().unwrap();
        let mut changed = fs::read(&path).unwrap();
        *changed.last_mut().unwrap() ^= 1;
        for content in [changed, list, Vec::new()] {
            fs::write(&path, content).unwrap();
            assert_eq!(
                manager.load_cached_catalogue(),
                Err(VoiceError::NoCatalogue)
            );
        }
    }

    #[test]
    fn sec003_the_shipped_keys_refuse_a_list_signed_by_another_key() {
        let (dir, pair, list) = (tempfile::tempdir().unwrap(), key_pair(), list("ku"));
        let web = replies(&[&list], &[sign(&pair, &list)]);
        let config = official(dir.path(), &pair, &web).config;
        assert_unsigned(VoiceManager::new(config, &web).unwrap().fetch_catalogue());
    }

    #[test]
    fn sec003_piper_s_own_list_is_refused_without_a_request() {
        let (dir, pair, web) = (tempfile::tempdir().unwrap(), key_pair(), Replies::default());
        for url in [OLD_URL, &OLD_URL.replace("/raw/", "/resolve/")] {
            let manager = at(url, dir.path(), &pair, &web);
            let reason = format!("{url} has no SHA-256 digests; use {PIPER_CATALOGUE_URL}");
            let expected = Err(VoiceError::CatalogueParse(reason));
            assert_eq!(manager.fetch_catalogue(), expected);
            assert_eq!(manager.load_cached_catalogue(), expected);
        }
        assert!(web.log.lock().unwrap().is_empty());
    }

    fn other_spellings(url: &str) -> [String; 14] {
        let with_host_end = |end: &str| {
            url.replace(".com/", &format!(".com{end}/"))
                .replace(".co/", &format!(".co{end}/"))
        };
        [
            url.replace("https://", "https://user:word@"),
            url.replace("voices.json", "%76oices%2Ejson"),
            url.replace("voices.json", "./voices.json"),
            url.replace("voices.json", "/voices.json"),
            url.replace("voices.json", "x/../voices.json"),
            url.replace("voices.json", "x/%2E%2e/voices.json"),
            with_host_end("."),
            with_host_end("%2E"),
            with_host_end(":0443"),
            with_host_end(":443"),
            format!("{url}?download=true"),
            format!("{url}#x"),
            format!("{url}/"),
            url.replace(".co", ".CO").replace("https", "HTTPS"),
        ]
    }

    #[test]
    fn sec003_another_spelling_of_the_official_address_needs_the_signature_too() {
        let (dir, pair, list) = (tempfile::tempdir().unwrap(), key_pair(), list("ku"));
        for url in other_spellings(PIPER_CATALOGUE_URL) {
            assert_ne!(url, PIPER_CATALOGUE_URL);
            let forged = replies(&[&list], &[sign(&key_pair(), &list)]);
            assert_unsigned(at(&url, dir.path(), &pair, &forged).fetch_catalogue());
            let signed = replies(&[&list], &[sign(&pair, &list)]);
            let manager = at(&url, dir.path(), &pair, &signed);
            assert_eq!(manager.fetch_catalogue(), Ok(1));
        }
    }

    #[test]
    fn sec003_another_spelling_of_piper_s_own_address_is_refused_too() {
        let (dir, pair, web) = (tempfile::tempdir().unwrap(), key_pair(), Replies::default());
        for url in other_spellings(OLD_URL) {
            assert_ne!(url, OLD_URL);
            let shown = url.replace("user:word@", "");
            let shown = shown.split(['?', '#']).next().unwrap();
            let reason = format!("{shown} has no SHA-256 digests; use {PIPER_CATALOGUE_URL}");
            let expected = Err(VoiceError::CatalogueParse(reason));
            assert_eq!(
                at(&url, dir.path(), &pair, &web).fetch_catalogue(),
                expected
            );
        }
        assert!(web.log.lock().unwrap().is_empty());
    }
}
