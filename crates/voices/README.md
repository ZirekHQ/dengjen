# dengjen-voices

Voice catalogue, resumable verified download, install and removal for dengjen. Blocking and
synchronous; HTTP sits behind the `Transport` trait, with a `ureq` + rustls default.

`config_path`, `installed_config_path`, `resolve_voices_dir` and `language_matches` give frontends
one definition of the installed-voice layout, the default voices directory and the installed-voice
language filter.

```rust
use dengjen_voices::{
    Config, UreqTransport, VoiceManager, PIPER_CATALOGUE_URL, PIPER_FILES_BASE_URL,
    PIPER_MODEL_TYPE,
};

let config = Config {
    voices_dir: "/home/me/.local/share/dengjen/voices".into(),
    model_type: PIPER_MODEL_TYPE.into(),
    catalogue_url: PIPER_CATALOGUE_URL.into(),
    files_base_url: PIPER_FILES_BASE_URL.into(),
};
let manager = VoiceManager::new(config, UreqTransport::new())?;
manager.fetch_catalogue()?;
let kurmanji = manager.list(Some("ku"))?;
manager.install("ku_TR-berfin_renas-medium", &mut |p| eprintln!("{}/{}", p.done, p.total), &|| false)?;
```

## Voice lists

- **Official list** (`PIPER_CATALOGUE_URL`): Piper's voices with a SHA-256 digest for every file and
  the Piper revision in every file path. It loads only with a valid minisign signature, which
  `fetch_catalogue` downloads from the same address plus `.minisig`. The cached copy is verified
  again each time it is loaded.
- **Your own list** (any other address): needs no signature. A voice installs only when each of its
  files has a SHA-256 digest.
- **Piper's own `voices.json`** has only MD5 digests. Its addresses are refused with an error that
  names the official list.

The signature also holds a version number, and a list signed without one is refused.
`fetch_catalogue` refuses an official list with a lower version than the cached one with
`VoiceError::OlderCatalogue`, and the cached list stays. The first download has no cached list to
compare with, so any correctly signed version is accepted. The same holds when the cached list no
longer passes its signature check. If a server keeps sending an old list that is not older than the
cached one, the crate does not detect it.

## Speech recognition models

With `model_type: STT_MODEL_TYPE` (`"stt"`) the manager serves the built-in `dengjen-stt` catalogue:
`catalogue_url` is unused, and an empty `files_base_url` means `STT_FILES_BASE_URL`. `install`
downloads and verifies one `.tar.bz2`, unpacks `model.int8.onnx` and `tokens.txt`, checks their
SHA-256 and removes the archive. `<voices_dir>/stt/<key>/` is the directory `Recognizer::new` loads.
Progress and `Voice::total_bytes` count the archive until the model is installed; unpacking reports
no progress but honours cancellation.

## Behaviour

Layout under `voices_dir`: `<model_type>/<key>/` holds installed voices with a `voice.json` sidecar.
Working state lives in `.staging/`, `.locks/`, `.old/` and `.trash/`, each namespaced by model type
(`.staging/<model_type>/<key>`), so model types can share one `voices_dir`; the catalogue cache in
`.catalogue/` is shared and keyed by URL.

- A voice is either fully installed or absent: files are verified in staging and the directory is
  renamed into place. An existing install is moved to `.old/` first, so no rename targets an
  existing directory (required on Windows). A failed replace or a failed disk sync moves it back. If
  that also fails, the old copy stays in `.old/`.
- The staged files are synced to disk before the swap. On Unix the directories are synced too, and
  the swap is synced before the previous voice is deleted.
- A backup stranded in `.old/` by a crash is restored by the next install or removal of that voice.
  `installed()` does not recover it, so until then the voice reads as not installed.
- `remove` parks the voice in `.trash/` before deleting it, so an interrupted removal never leaves a
  half-deleted voice that looks installed.
- A file larger than its catalogue size, or one that fails its digest, is discarded and the install
  fails. A download that ends early is kept and resumed by the next install.
- Partial downloads are named by the catalogue digest, so a partial file from an older catalogue
  revision is discarded, not resumed. Files already verified in staging are kept across resumed
  installs. On Windows a voice with open files cannot be replaced or removed; the call returns an
  I/O error and the installed voice stays as it was.
- `install` and `remove` take an OS advisory lock per key; a concurrent call returns
  `VoiceError::Busy`.
- `fetch_catalogue` compares and saves the list under an OS advisory lock, `.catalogue.lock`. A
  concurrent fetch waits for it, so an older list never replaces a newer one.
- A catalogue is rejected as a whole when it has an unsafe path, a path segment over 255 bytes, a
  file without a digest or a voice without files. The same holds when two files of one voice share a
  name, or when a file is named `voice.json` or like the partial download of another file. A
  `phoneme_type` that is not 1 to 32 characters from `a-z`, `0-9`, `_` and `-` also rejects it.
- `install` refuses a voice whose `phoneme_type` is not in `PIPER_PHONEME_TYPES` with
  `VoiceError::UnsupportedPhonemeType`, before any download. A voice without the field is not checked.
- `UreqTransport` honours `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY`, follows up to
  five `https` redirects (also to other hosts; digests still gate every file) and fails a body read
  that stalls for 30 seconds (`UreqTransport::with_stall_timeout` changes that). One connection
  lives for at most an hour; a download that is still running then continues on a new connection
  when the server supports ranges.
- The C API is `libdengjen-voices` (`crates/frontends/capi-voices`).

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
