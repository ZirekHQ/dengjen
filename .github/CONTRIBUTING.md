# Contributing to Dengjen

Thanks for taking the time to contribute. Agreeing to the CLA below is required before a PR can be
merged. The two conventions after it make reviews easier and keep the project's history useful;
neither is required.

## Contributor License Agreement (required)

Before your first PR is merged, read the [Contributor License Agreement](../CLA.md) and agree to it
by adding a comment to the PR that holds only this sentence:

> I have read the Zirek Individual Contributor License Agreement, version 2.0, and I agree to it.

The `CLA` check on the PR turns green once the person who opened it, and every commit author and
committer, have agreed, each from their own account. You only agree once per CLA version: the check records it, so your later PRs pass without a
new comment. If it lists an email instead of your name, that commit's email isn't linked to your
GitHub account; add the email to your account or amend the commit, then push again.

Commits by `natives-bot@users.noreply.github.com` need no agreement on a PR that Renovate opened.

You keep the copyright in your work. The CLA lets the project change its licence later without
tracking down every contributor, for example to publish the apps in stores whose terms conflict
with the GPL. Dengjen stays GPL-3.0-or-later today, and every release published under that licence
stays available under it. A Developer Certificate of Origin (DCO) sign-off would not be enough: it
only confirms that you may submit the work under the current licence.

If an AI tool produced any part of your change, say so in the pull request or issue: name the tool,
the model and the parts it produced (section 5 of the CLA).

## Org rules

Every ZirekHQ repository follows the [org rules](https://github.com/ZirekHQ/.github/blob/main/AGENTS.md): nothing derived from eSpeak NG outside espeak-ng-oxide and the current Kurmanji data in eDeng's `edeng-kmr`, pronunciation rules and word lists in eDeng, a named source and licence for every language data file, and one owning repository per feature. The [decision records](https://github.com/ZirekHQ/.github/blob/main/docs/decisions/README.md) explain why.

Before you add a feature, check which repository owns it on the org [architecture page](https://github.com/ZirekHQ/.github/blob/main/docs/architecture.md). This repository's structure is in [`architecture.adoc`](../docs/modules/ROOT/pages/architecture.adoc); update it in the same pull request when your change alters it.

## Commit signing (recommended)

A signed commit lets anyone verify it actually came from you, not someone spoofing your name and
email. GitHub marks signed commits "Verified," and it's one of the cheapest supply-chain
protections available. See [GitHub's guide to commit signing](https://docs.github.com/en/authentication/managing-commit-signature-verification)
for GPG, SSH, or S/MIME setup — a few minutes, one time.

## Conventional Commit PR titles (recommended)

We squash-merge, so the PR title becomes the commit that lands on `main`. Prefixing it with a
type — `feat:`, `fix:`, `chore:`, `docs:`, `refactor:`, `test:` — lets us auto-generate changelogs
and keeps `git log` skimmable. Example: `fix: handle empty phoneme_id_map entries in piper`. See
[conventionalcommits.org](https://www.conventionalcommits.org/) for the full spec.

Not following either convention won't block your PR — a maintainer may just tweak the title or
ask you to sign before merging.

## Fuzzing

Each phonemizer/model crate with a `fuzz/` directory has one or more `cargo-fuzz` targets. The
`fuzz-build` job in `rust-lint.yaml` builds them on every PR so they don't bit-rot.
[`fuzz.yaml`](workflows/fuzz.yaml) runs each target for two minutes every Tuesday and Friday (or on dispatch,
with a `seconds` input), carries the corpus between runs, and uploads a crash artifact when one
is found. To run a target yourself, use `cargo +nightly fuzz run <target>` from the crate that owns
it.

Each `fuzz/` directory has its own `Cargo.lock`, and so does `apps/linux`. After you change a dependency, run
`bash scripts/sync-lockfiles.sh` and commit the lock files it updates. CI fails when one is stale.

## Benchmarks

`crates/audio/ops` and `crates/dengjen/synth` each have `divan` benches.

- **`audio/ops`** is self-contained (synthetic samples). The `benchmarks` job in `rust-lint.yaml`
  runs it and posts the numbers to the job summary.
- **`synth`** needs real voices. [`synth-bench.yaml`](workflows/synth-bench.yaml) runs on pull
  requests that touch the synth path (`crates/dengjen/synth`, `core`, `models/piper`,
  `models/kokoro`, `crates/text/espeak-phonemizer`, `crates/text/phonemizer`),
  `crates/audio/**`, `Cargo.lock`, `rust-toolchain.toml`, the fixture manifest or
  `run-synth-bench.sh`. It benches the merge base and the PR merged onto it on the same runner,
  with `DIVAN_SAMPLE_SIZE=3` for the Piper benches (Kokoro keeps its own), and writes base-vs-head tables of median times to the job summary. If a
  PR changes `bench-fixtures.json`, the base run downloads the fixtures pinned by the base's
  manifest instead of reusing the PR's. A case that is 2x or more slower than the base raises a
  warning annotation. The job is advisory and never a required check. Runs on `main` (after each
  merge that touches those paths, weekly, and manual) use `DIVAN_SAMPLE_SIZE=10` and store the raw
  output as a `bench-main-<sha>` artifact; manual runs on other refs only write the job summary.
  The compare-script unit tests run separately in `bench-script-test.yaml`.
- **Fixtures** are two Piper voices (`en_US-lessac-medium` as `std`, LJ Speech medium as `rt`) and
  one Kokoro voice (`af_bella`). They are archives on the `bench-fixtures-v2` release of this
  repo, pinned by sha256 in [`bench-fixtures.json`](bench-fixtures.json) and downloaded from the
  release on a cache miss.
  Only runs on `main` save the `actions/cache` entries, because a PR-scoped cache is invisible to
  other PRs. Merging a fixture change seeds the cache through the `main` push run; the weekly run
  does too. Until then PR runs download from the release.
- **Piper `rt`** (`encoder.onnx` + `decoder.onnx`) has no upstream export, so it is exported from
  a Piper checkpoint. The notes of the `bench-fixtures-v2` release list the steps. Its test runs in
  `piper-real-voice-e2e`, which fails when a stream test skips. `run-synth-bench.sh` skips its
  benches (`--skip bench_realtime`), so run them locally.

Running synth benches locally: download the release archives, extract `piper-std.tar.gz` into
`crates/dengjen/synth/models/std` and `kokoro.tar.gz` into `crates/dengjen/synth/models/kokoro`,
point `DENGJEN_ESPEAKNG_DATA_DIRECTORY` at the directory holding `espeak-ng-data`, then run
`cargo bench -p dengjen-tts --bench benchmarks -- --skip bench_realtime`. Without fixtures the
tests self-skip and the benches panic.

Changing a fixture: run `.github/scripts/build-bench-fixtures.sh OUT_DIR` with `PIPER_REV` and
`KOKORO_REV` set to the upstream commits. The script does not build `piper-rt.tar.gz`. Upload every
archive in `bench-fixtures.json`, unchanged ones included, to a new release tag, and update `tag` and
`sha256` there. Never overwrite an existing release asset. Fixture
tags must not start with `v`, which is what keeps `notify-docs.yaml` from pinging the docs site.

The STT clip (`stt-clip.f32`, a FLEURS Kurmanji sentence under CC-BY-4.0, raw f32 mono at 24 kHz) is
pinned the same way in [`stt-fixtures.json`](stt-fixtures.json) on the `stt-fixtures-v1` release. Point
`DENGJEN_STT_CLIP` at it, plus `DENGJEN_STT_MODEL_DIR`, to run the `dengjen-stt` clip test.

CI's `piper-real-voice-e2e` and `kokoro-real-voice-e2e` jobs run the real-voice *tests* on the
weekly schedule, on manual dispatch, and on pull requests that touch `crates/dengjen`,
`crates/text`, `crates/audio`, `crates/frontends/cli`, `Cargo.lock`, `rust-toolchain.toml` or the
fixture manifest and scripts. They use the same sha256-pinned fixtures from `bench-fixtures.json`
and share the bench job's fixture cache, except `piper-rt`, which is downloaded on each run.

Some tests return early (and pass) unless their fixture environment variable is set. CI sets only
the ones whose fixture a job already downloads:

| Variable | Test | In CI |
| --- | --- | --- |
| `DENGJEN_KOKORO_VOCAB` | `every_table_symbol_exists_in_the_kokoro_vocab` (Kokoro, `japanese` feature) | Set by `kokoro-real-voice-e2e` from the fixture's `config.json`. |
| `DENGJEN_KOKORO_TEST_VOICE_CONFIG` | `e2e_real_voice.rs`, and `real_voices.rs` and one vocabulary test in `tests/kokoro` | Set by `kokoro-real-voice-e2e`, which runs `e2e_real_voice.rs` only. The others need the Kokoro v1.0 voice with all its speakers. Point it at that voice's `config.json` locally. |
| `DENGJEN_JA_DICT_DIR` | Japanese G2P tests in `dengjen-tts-piper` and `dengjen-tts-kokoro` (`japanese` feature) | Set by the `coverage` job's Piper and Kokoro `japanese` steps and by the `feature-matrix` job's test step. Each job downloads the sha256-pinned jpreprocess `naist-jdic-jpreprocess.tar.gz`. The Kokoro `japanese` tests fail without it. |
| `DENGJEN_MELOTTS_TEST_VOICE_CONFIG` | `tests/melotts/real_voices.rs` in `dengjen-tts-melotts` | Not set, so the tests skip. No MeloTTS fixture archive exists. Point it at the voice's `config.json` locally. The test requires 44100 Hz and exactly 60928 samples, as given by the English voice whose `model.onnx` has SHA-256 `bf30582eb1b012250a35b1a4a80e7dfbcf8485e7bb9de0d95efbbeef0e4ad86d`. |
| `DENGJEN_PIPER_TEST_VOICES` | `tests/piper/real_voices.rs` in `dengjen-tts-piper` | Not set, so the tests skip. Point it at a folder that holds `std/model.onnx.json` and `rt/config.json`. |

The Python wheel tests (`crates/frontends/python/tests`) run on every PR in the `linux` job of
`CI.yaml`, and nightly on macOS in `macos-nightly.yaml`; the Go and Java binding suites run in the
`bindings-go` and `bindings-java` jobs of `rust-lint.yaml`.

Hosted macOS arm64 runners often never pick up a job (actions/runner#4833), so pull requests run no
macOS jobs until #647 is resolved. `macos-nightly.yaml` runs them every night on `main`; run it by
hand to check a change before merging it.

## Workspace dependencies

`crates/workspace-hack` unifies feature flags for shared dependencies across the workspace's 13
crates (via [`cargo-hakari`](https://docs.rs/cargo-hakari)), so CI jobs that check the same crate
under different feature combinations (e.g. `coverage`) don't force a rebuild of shared deps on
every switch. After adding, removing, or changing the features of a dependency, run
`cargo hakari generate` and commit the result — CI's `hakari` job fails if it's stale. Use the
version that CI pins, because releases differ in the file they generate:
`cargo install cargo-hakari --version 0.9.39 --locked`.

## Approved API breaks

The `semver-checks` job compares the public Rust API with the latest release tag. When a pull
request breaks or deprecates an item on purpose, add one line for each item the job names to
[`semver-approved-breaks.tsv`](semver-approved-breaks.tsv): crate, lint, item and pull request,
separated by tabs. Copy the item without its source location, for example
`variant VoiceError:OlderCatalogue`. Items that share a name need one line each. The job fails on an item that is not listed and on a line that no longer
matches. The Prepare release workflow empties the list.

## Releasing

`prepare-release.yaml` opens the release PR with the optional `RELEASE_PR_TOKEN` repository secret
(a fine-grained PAT or GitHub App token with Contents and Pull requests write access) and falls
back to `GITHUB_TOKEN` when it is unset. A PR created with `GITHUB_TOKEN` triggers no
`pull_request` workflows, so without `RELEASE_PR_TOKEN` the release PR gets no CI and required
checks never report; a maintainer must then close and reopen it, or push to it, to start them.

Jobs that read the secrets below or use Trusted Publishing run in the `publish` environment. Its deployment
branch policy allows `main` only, so keep these secrets in that environment and not at organization
or repository level: `JRELEASER_MAVENCENTRAL_USERNAME`, `JRELEASER_MAVENCENTRAL_PASSWORD`,
`JRELEASER_GPG_*`, `DEPLOY_APP_*` and `SIGNPATH_API_TOKEN`. Use these exact names: the publishing jobs
read them, so a Maven Central credential stored as `SONATYPE_*` does not reach them.

Maintainers only. `Cargo.toml`'s `[workspace.package].version` is the single source of truth every
published artifact tracks in lockstep — the Rust crates, Java bindings, the `dengjen-tts-go`
mirror, the gRPC server release, and the Python wheels all track it.

1. Run the **Prepare release** workflow (`workflow_dispatch`, from the Actions tab), leaving
   `new_tag` blank. It computes the next semver version from Conventional Commit subjects merged
   since the last `vX.Y.Z` tag (`fix:`/etc → patch, `feat:` → minor, `!`/`BREAKING CHANGE:` →
   major, only docs/chore/style/refactor/test/ci/build/perf since the last tag means no release) and opens a PR
   bumping every hand-synced copy of it.
2. Review and merge that PR. **This is the release gate** — merging it releases the version in the
   diff, with nothing further to confirm: [`release.yaml`](workflows/release.yaml) tags that merge
   commit `vX.Y.Z` and runs [`publish-crates.yaml`](workflows/publish-crates.yaml) (crates.io),
   [`publish-java.yaml`](workflows/publish-java.yaml) (Maven Central),
   [`publish-go.yaml`](workflows/publish-go.yaml) (the `ZirekHQ/dengjen-tts-go` mirror, a tag per release; the
   `go-main` job then moves that repository's `main`, which needs the deploy App on the pull-request rule's bypass
   list, and fails without holding back the release),
   [`publish-grpc.yaml`](workflows/publish-grpc.yaml) (the gRPC server's GitHub Release), and
   [`publish-python.yaml`](workflows/publish-python.yaml) (wheel build) as jobs of that same run.
   `release.yaml` then uploads the wheels to PyPI (Trusted Publishing for `pydengjen`, registered
   for both `release.yaml` and `prepare-release.yaml` because PyPI rejects reusable workflows) and
   publishes one whole-repo GitHub Release once crates/java/go/grpc/python all succeed. On the
   override path below, `prepare-release.yaml` does the PyPI upload after `release.yaml` returns.
   Once crates, gRPC and PyPI are out, [`post-publish-smoke.yaml`](workflows/post-publish-smoke.yaml)
   installs them and fails the run if they do not work, on both paths.

   The run is staged so that nothing permanent goes out until everything that can be checked has
   been:
   1. Every artifact is built, `cargo package` checks the whole workspace and `twine check` the
      wheels. Nothing leaves CI.
   2. The Java bundle is measured (`scripts/check-release-size.sh`: 2 MB when the natives are
      unchanged, `JAVA_NATIVES_BUDGET_MB` when they change) and uploaded to Maven Central as a
      deployment that waits for validation. Central's monthly quota shows up here, so a refusal
      stops the release before anything is public.
   3. crates.io, PyPI, the Go mirror and the gRPC release, which cannot be undone.
   4. The Java deployment is promoted (`promote-java.yaml`), or dropped if step 3 failed; then the
      whole-repo GitHub Release, the docs site and the announcement.

   When Maven Central refuses uploads for a while (the free plan allows 80 MB a month), set the
   repository variable `SKIP_MAVEN_CENTRAL` to `true`: the release then leaves Java out and says so
   in its notes. Delete the variable to bring Java back.
3. **Direct-release override**: setting `new_tag` (and optionally `previous_tag` — overrides the
   Java changelog baseline — and `dry_run`) on **Prepare release** skips `next-version.sh`,
   `bump-version.sh`, and the PR entirely, and hands off straight to `release.yaml` for the
   tag/publish given in `new_tag`. Because this bypasses the PR review that's normally the release
   gate, it requires approval on the `release` environment (Maintainers team) before it runs.
   **Self-approval is currently still possible** — the environment's `prevent_self_review` setting
   hasn't been flipped to `true` yet (repo Settings, tracked separately, not part of any workflow
   file); until it is, "requires approval" means a click, not necessarily a second person.

If publishing fails partway through, retry — no new tag needed either way, since every publish
step is idempotent (skips an artifact already published):
- Same version, still current on `main`: use GitHub's "Re-run failed jobs" on the original
  `release.yaml` run (Actions tab). It re-runs just the failed job(s) against that run's own
  commit, no new dispatch needed. If the run dropped its Maven Central deployment (the
  "Maven Central (drop)" job ran), use "Re-run all jobs" instead, so Java is staged again; the
  publishes that already went out skip themselves.
- Stale version (a newer version has since bumped past it on `main`): run **Prepare release**
  again, this time from the old tag (`--ref v<old-version>` on the CLI, or pick it from the
  branch/tag dropdown in the Actions tab) with `new_tag: v<old-version>` set. This is the
  direct-release override path above — it takes the version from `new_tag` directly (checked
  against that ref's own `Cargo.toml` to catch a mismatch, but not read from it), and the
  tag-push step's existing-tag branch reuses the tag rather than erroring, so it doesn't need
  `main` to still be at that version. Only works for tags
  cut *after* this override path shipped — dispatching against an older tag runs *that tag's* copy
  of these workflow files, which won't have the `new_tag` input or the `workflow_call` trigger this
  retry path depends on. The `publish` environment allows `main` only, so an administrator adds
  the tag `v<old-version>` to its deployment policy for this run and removes it afterwards. A tag
  whose workflow files do not use the `publish` environment cannot read the publishing secrets.

### A tagged commit that needs a fix

Both retries above build the tagged commit. When that commit itself is broken, the tag may move
only if nothing was published from it. Otherwise leave the tag and release a new patch version.

Check all of these for `X.Y.Z` before touching the tag:

- No run of this release is still running or waiting for approval.
- crates.io has no `X.Y.Z` of any crate that `publish-crates.yaml` publishes.
- PyPI has no `pydengjen` `X.Y.Z`.
- Maven Central has no `dengjen-tts` `X.Y.Z`, and neither `dengjen-tts-natives` nor
  `dengjen-stt-natives` was first published by this release. A staged deployment does not show
  there: drop any the release left behind, in the Central Portal or with
  `scripts/central-deployment.sh drop <deployment-id>`.
- `ZirekHQ/dengjen-tts-go` has no `vX.Y.Z` tag, and no run pushed one and rolled it back (the Go
  module proxy may have cached it).
- There is no GitHub release for `vX.Y.Z`, `grpc-release-vX.Y.Z` or `java-vX.Y.Z`. Releases here are
  immutable: a published release's tag name cannot be reused, even after deleting the release.

A lookup that fails for any reason other than "not found" proves nothing; repeat it.

Then:

1. Merge the fix into `main`. `Cargo.toml` must still say `X.Y.Z`; if `main` has moved to a newer
   version, release that instead. Everything else merged since the tag ships too.
2. Run **Prepare release** from `main` with `new_tag: vX.Y.Z` and `dry_run` set. The old tag can stay
   for this run.
3. When it passes, delete the tag: `git push origin :refs/tags/vX.Y.Z`. The `Release Immutability`
   tag ruleset blocks this for everyone it does not exempt.
4. Run **Prepare release** from `main` again with `new_tag: vX.Y.Z`, without `dry_run`. It creates the
   tag on the current commit and publishes. If `main` has advanced since the dry run, dry-run again
   first.

Never re-run jobs of the old release run: they still build the old commit and can publish it as
`X.Y.Z`.

### Adding a published crate

Releases publish to crates.io with Trusted Publishing, which cannot create a crate. Before the next
release, a maintainer must:

1. Add the crate to a tier in [`publish-crates.yaml`](workflows/publish-crates.yaml), after the
   crates it depends on.
2. Create it on crates.io by hand. Publish an empty `0.0.0` placeholder from a scratch directory
   outside this repository (`cargo new --lib --vcs none <name>`, set `version`, `description`, `license` and
   `repository`, then `cargo publish` with a token allowed to publish new crates). A placeholder
   needs none of the crate's dependencies to be published first.
3. In the crate's crates.io settings, add two Trusted Publisher entries for `ZirekHQ/dengjen`: one
   for `release.yaml` and one for `prepare-release.yaml`.

The release's package check fails, before anything is published, while a listed crate is missing
from crates.io. It cannot check the Trusted Publisher entries.

## Getting started

See [README.md](../README.md) for build instructions and [AGENTS.md](../AGENTS.md) for the lint
and CI conventions enforced on this repo.

## Verifying release artifacts

The gRPC server zip and the SBOM (`dengjen-tts-<version>.cdx.json`) on a GitHub release carry build
provenance attestations: `gh attestation verify <file> --repo ZirekHQ/dengjen`. The Go module
ships `SHA256SUMS` for its bundled native libraries; the release's verify job checks the fetched
module against the build, and a mismatch deletes the release's own tag.
