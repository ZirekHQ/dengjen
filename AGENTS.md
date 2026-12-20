# Dengjen

Cross-platform Rust engine for neural speech models: text to speech (Piper, Kokoro, MeloTTS ONNX voices) and speech recognition. Human contributors: see [`.github/CONTRIBUTING.md`](.github/CONTRIBUTING.md).

# Layout
- `crates/dengjen/{core,models,synth}`: the engine. `crates/dengjen/loader`: picks the model backend for a voice config. `crates/text/*`: phonemizers. `crates/audio/ops`, `crates/stt`, `crates/voices`: audio ops, recognition, voice catalogue.
- `crates/frontends/*`: C API, JNI, CLI, gRPC, Python, SAPI and speechd frontends. `bindings/{android,apple,go,java}`: platform bindings.
- `crates/workspace-hack` (cargo-hakari): after adding, removing or changing the features of a dependency, run `cargo hakari generate`, then `bash scripts/sync-lockfiles.sh`, and commit the result. `apps/linux` and the fuzz crates have their own `Cargo.lock`, and the script updates them all.
- Docs site: `docs/modules/ROOT/pages` (Antora).
- Architecture: [`architecture.adoc`](docs/modules/ROOT/pages/architecture.adoc) for this repository, and the org-wide [architecture page](https://github.com/ZirekHQ/.github/blob/main/docs/architecture.md). Read both before you add a crate, a frontend or a dependency between them. Update `architecture.adoc` in the same change, and the org page in a linked pull request in `ZirekHQ/.github`.

# Rust Code Standards & Architecture
- **Error Handling**:
  - Return explicit `Result<T, E>` / `DengjenResult<T>`. No panics or `.unwrap()`/`.expect()` on reachable paths outside `#[cfg(test)]`. A `.unwrap()` inside a `const` initializer is evaluated at compile time and is fine.
  - Use shared domain error enums; convert explicitly at FFI/C-API boundaries.
  - Do NOT perform bulk unwrap/indexing sweeps (`unwrap_used`, `indexing_slicing` are deferred).
  - gRPC errors keep their status mapping and never expose internal cause chains to clients.
- **Idiomatic Rust**:
  - `impl Trait` > `Box<dyn Trait>` where possible.
  - Avoid unneeded `.clone()` calls or superfluous `#[derive]` attributes.
  - Prefer iterator combinators (`map`, `filter_map`, `fold`) over explicit loops.
- **Unsafe & FFI Policy**:
  - Non-FFI crates must maintain `#![forbid(unsafe_code)]`.
  - Inside `unsafe fn`, scope `unsafe { }` blocks strictly to the minimal raw pointer/FFI operation (no blanket function blocks).
  - Every `unsafe fn` MUST have a `# Safety` doc comment defining caller obligations.
  - Every `unsafe { }` block MUST have a `// SAFETY:` comment immediately above it explaining soundness.
  - Do not use Miri if linked C libraries/FFI are present; rely on AddressSanitizer (`asan`).
- **Audio and text**:
  - Audio code treats non-finite samples explicitly and operates on whole interleaved frames.
  - Chunked streaming output matches the one-shot path: never add processing (such as edge fades) to only one of them.
  - Number normalization in phonemizers covers sign, decimals, leading zeros and currency symbols, with a test for each.
- **Comments**: state the contract or invariant, never history or measurements; those belong in the PR description.

# Tests
- Tests compile and pass on Windows: gate Unix-only calls, use valid directory names and a unique temporary directory per test.
- Assert the actual output (not silent, the expected phrase, the expected index), not only that a call succeeded.
- A fixture that is configured but fails to load fails the test; only an absent fixture self-skips.
- Never edit a test to make it pass.

# CI, Release and Scripts
- Workflows and `scripts/*.sh` propagate every failure (hash, download, API lookup) and fail loudly when a preflight or status check is inconclusive.
- Release and publish workflows are safe to re-run: a retry never duplicates a tag or release, and new release tags come only from `main`.
- Validate `workflow_dispatch` inputs in a step before use, and gate publishing on the release approval.
- `scripts/test-*.sh` assert the script's exact message, not a substring, and stub only code paths the script has.
- `[workspace.package].version` in the root `Cargo.toml` is the single version for every published artifact. Change it only through the Prepare release workflow (`scripts/bump-version.sh`); see `.github/CONTRIBUTING.md#releasing`.

# Verification Gates (Run Before Finalizing)
- Clippy: `cargo clippy --workspace --lib --bins -- -D warnings`
- Format: `cargo fmt --all -- --check`
- Tests: `cargo test --workspace --no-fail-fast` (plain `cargo test` stops at the first failing crate and never reaches the rest of the workspace). Needs `espeak-ng` installed or `DENGJEN_ESPEAKNG_DATA_DIRECTORY` pointed at its data dir — see `.github/workflows/rust-lint.yaml`'s `asan` job for the same recipe. `dengjen-tts`'s `test_lazy_stream`/`test_parallel_stream`/`test_realtime_stream` self-skip (print and pass) when real Piper voice fixtures aren't at `crates/dengjen/synth/models/{std,rt}/`, which is the case by default; see `.github/CONTRIBUTING.md#benchmarks`.
- Dependencies & Licenses: `cargo deny check licenses bans sources`

# Docs
- Update `README.md`, crate READMEs, `docs/modules/ROOT/pages` and doc comments in the same change as the code.
- Docs claim only what the code does: qualify claims by platform, feature and scope.

# Git
- PRs are squash-merged; the PR title is the commit on `main`. Use a Conventional Commit title ending in `(#issue)` or `NO_ISSUE`.
- Name branches `<type>/<issue>_<snake_case_description>` (`<issue>` is the bare number, e.g. `745`), or `<type>/NO_ISSUE_<snake_case_description>` when no issue exists.
- Contributors must sign the CLA (`CLA.md`).
- Keep pre-existing issues unrelated to the assigned issue out of the change; file an issue for them instead.

# Org rules
These hold in every ZirekHQ repository. The reasons are in the [decision records](https://github.com/ZirekHQ/.github/blob/main/docs/decisions/README.md); the full list is [`ZirekHQ/.github/AGENTS.md`](https://github.com/ZirekHQ/.github/blob/main/AGENTS.md). If a rule here and a rule above disagree, open an issue in `ZirekHQ/.github` instead of choosing one.
- Nothing derived from eSpeak NG outside espeak-ng-oxide and the current Kurmanji data in eDeng's `edeng-kmr`: no code, data files, rules or recorded output.
- espeak-ng-oxide is a bridge for languages eDeng lacks: only dengjen's `espeak` feature reaches it, App Store builds leave it out, and it retires one language at a time.
- Text-to-phoneme rules, lexicons and normalization belong in eDeng. dengjen picks a language's phonemizer only in `dengjen-phonemizer`.
- eDeng is MPL-2.0 (`edeng-kmr` GPL until the clean pack). App Store builds use only permissive or MPL-2.0 dependencies.
- Every language data file names its real source and licence.
- A language moves to eDeng only with voices trained on its sound set.
- Each feature has one owning repository; check the [ownership table](https://github.com/ZirekHQ/.github/blob/main/docs/architecture.md#who-owns-what) before adding one.
