# eSpeak NG Sys Bindings

Raw, unsafe FFI bindings to espeak-ng, generated with `bindgen` from `wrapper.h`. `build.rs` downloads the espeak-ng commit pinned in `espeak-ng.lock`, checks its sha256, builds it via CMake and statically links `espeak-ng`, `ucd`, and `speechPlayer`. Consumed by `dengjen-espeak-phonemizer`, which wraps these bindings in a safe API.

The crate ships no espeak-ng source, because the language data alone exceeds crates.io's 10 MiB limit for a published crate. The pin is a commit of the [`austek/espeak-ng`](https://github.com/austek/espeak-ng) fork: an upstream commit plus backported memory-safety fixes. It is not a release, because the latest release (1.52.0) predates fixes this project needs, such as Kurmanji word stress.

## Building offline

Set `ESPEAK_NG_SOURCE` to an espeak-ng checkout or a `.tar.gz` of one (GitHub's archive layout, with a leading directory) and the build skips the download. `build.rs` patches a copy of that source, and the build fails if a patch does not fit. The commit in `espeak-ng.lock` always fits; another commit fits only while it still holds the text each patch replaces.

On Windows `build.rs` copies the file that a symlink in the archive points to, so unpacking the archive needs neither administrator rights nor Developer Mode. The build fails there if a symlink points to a directory, to a missing file, or to another symlink that comes later in the archive.

## Re-pinning

`scripts/update_espeak.py [COMMIT]` rewrites `espeak-ng.lock` for a commit of the fork (default: the `fix/NO_ISSUE_backport_memory_fixes` branch).

## docs.rs

docs.rs builds without network access, so with `DOCS_RS` set `build.rs` uses the bindings checked in under `docsrs/` and links nothing. Regenerate `docsrs/bindings.rs` from a normal build's `OUT_DIR/bindings.rs` when `wrapper.h` or the pin changes the API.

## Dependencies

- [espeak-ng](https://github.com/espeak-ng/espeak-ng)

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
