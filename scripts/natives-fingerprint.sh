#!/usr/bin/env bash
# Fingerprints everything that determines the Java native libraries: the sources of the crates
# the selected natives kind links (workspace version lines stripped, so a version bump alone is not
# a native change; dev-dependency tables stripped, since they never reach the libraries) and the
# third-party crates the published build links.
#
# The root Cargo.toml counts only for the sections that change how code is built ([workspace.package]
# and [profile.*]); its member list and [workspace.dependencies] would make every new workspace
# crate republish ~50 MB of unchanged natives, and the dependencies that matter are already covered
# by `cargo tree`, which also shows the features crates/workspace-hack turns on.
#
#   natives-fingerprint.sh            print the fingerprint
#   natives-fingerprint.sh --update   rewrite the kind's record file
#   natives-fingerprint.sh --check    fail when the committed fingerprint is stale
#   natives-fingerprint.sh --sources  print the hashed sources, without running cargo
#   natives-fingerprint.sh --check-bump <base-ref>
#                                     fail when the fingerprint changed but the kind's version did not,
#                                     unless natives-fingerprint-aliases pairs the old and new fingerprint
#
# NATIVES_KIND=tts (default) uses natives.fingerprint and nativesVersion; NATIVES_KIND=stt uses
# stt-natives.fingerprint and sttNativesVersion (dengjen-stt-natives).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

gradle=bindings/java/build.gradle.kts
aliases=bindings/java/natives-fingerprint-aliases
case "${NATIVES_KIND:-tts}" in
  tts)
    record=bindings/java/natives.fingerprint
    source_roots="crates/core crates/dengjen crates/text crates/audio crates/frontends/capi"
    tree_args=(-p libdengjen --features ort-dylib)
    extra_files=""
    version_key=nativesVersion ;;
  stt)
    record=bindings/java/stt-natives.fingerprint
    source_roots="crates/stt crates/frontends/capi-stt"
    extra_files="scripts/assemble-natives.sh scripts/ort-gate.sh scripts/ort_version.py"
    tree_args=(-p libdengjen-stt)
    version_key=sttNativesVersion ;;
  *) echo "unknown NATIVES_KIND '${NATIVES_KIND}'" >&2; exit 2 ;;
esac

# The [workspace.package] and [profile.*] tables of a manifest, version lines stripped.
build_sections() {
  awk '/^\[/ { keep = ($0 == "[workspace.package]" || $0 ~ /^\[profile\./) } keep' "$1" \
    | sed -E 's/version = "[^"]*"//'
}

# A manifest without its dev-dependency tables, which never reach the built libraries.
strip_dev_dependencies() {
  awk '/^[[:space:]]*\[/ { h = $0; gsub(/[[:space:]"]|\047/, "", h); skip = (h ~ /^\[(target\..+\.)?dev[-_]dependencies(\..+)?\](#.*)?$/) } !skip' "$1"
}

aliased() {
  awk -v old="$1" -v new="$2" '$1 == old && $2 == new { found = 1 } END { exit !found }' "$aliases"
}

sources() {
  printf '== Cargo.toml (build sections)\n'
  build_sections Cargo.toml
  # shellcheck disable=SC2086
  {
    git ls-files rust-toolchain.toml .cargo $source_roots \
      | grep -E '(\.(rs|toml|json|c|h)|/config)$' \
      | grep -vE '/(tests|benches|examples)/'
    for file in $extra_files; do echo "$file"; done
  } \
    | LC_ALL=C sort \
    | while read -r file; do
        printf '== %s\n' "$file"
        case "$file" in
          *.toml) strip_dev_dependencies "$file" | sed -E 's/version = "[^"]*"//' ;;
          *) cat "$file" ;;
        esac
      done
}

# A trailing " (*)" marks a subtree cargo printed earlier, not a new input, so strip it before sorting.
dependencies() {
  cargo tree --color never --locked "${tree_args[@]}" --target all -e normal,build,features \
    --prefix none \
    | sed 's| ([*])$||' | grep -v '(/' | LC_ALL=C sort -u
}

fingerprint() {
  { sources; printf '== dependencies\n'; dependencies; } | sha256sum | cut -d' ' -f1
}

# Printed on a failed check so a CI mismatch can be compared section by section with a local run.
diagnose() {
  echo "sources:      $(sources | sha256sum | cut -d' ' -f1)" >&2
  echo "dependencies: $(dependencies | sha256sum | cut -d' ' -f1)" >&2
}

nativesVersion() { grep -m1 "^val ${version_key} = "; }

case "${1:-}" in
  "") fingerprint ;;
  --sources) sources ;;
  --update) fingerprint > "$record"; echo "updated $record" ;;
  --check)
    if [ "$(fingerprint)" != "$(tr -d '[:space:]' < "$record")" ]; then
      echo "::error::the native inputs changed: run NATIVES_KIND=${NATIVES_KIND:-tts} scripts/natives-fingerprint.sh --update and bump ${version_key} in ${gradle}" >&2
      diagnose
      exit 1
    fi
    ;;
  --check-bump)
    base="${2:?usage: $0 --check-bump <base-ref>}"
    git rev-parse --verify -q "${base}^{commit}" > /dev/null \
      || { echo "::error::cannot resolve the base ref ${base}" >&2; exit 1; }
    [ -r "$aliases" ] || { echo "::error::cannot read ${aliases}" >&2; exit 1; }
    [ -r "$gradle" ] || { echo "::error::cannot read ${gradle}" >&2; exit 1; }
    base_gradle="$(git show "${base}:${gradle}" 2>/dev/null)" \
      || { echo "::error::cannot read ${gradle} at ${base}" >&2; exit 1; }
    old="$(git show "${base}:${record}" 2>/dev/null | tr -d '[:space:]' || true)"
    new="$(tr -d '[:space:]' < "$record")"
    alias_status=1
    if [ "$old" != "$new" ]; then aliased "$old" "$new" && alias_status=0 || alias_status=$?; fi
    [ "$alias_status" -le 1 ] || { echo "::error::cannot read ${aliases}" >&2; exit 1; }
    if [ "$old" != "$new" ] && [ "$alias_status" -eq 1 ] \
      && [ "$(printf '%s\n' "$base_gradle" | nativesVersion)" = "$(nativesVersion < "$gradle")" ]; then
      echo "::error::${record} changed but ${version_key} did not; bump ${version_key} in ${gradle}" >&2
      exit 1
    fi
    ;;
  *) echo "usage: $0 [--update|--check|--sources|--check-bump <base-ref>]" >&2; exit 2 ;;
esac
