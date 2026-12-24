#!/usr/bin/env bash
# Tests scripts/semver-packages.sh against two small cargo workspaces.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/semver-packages.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# crate <root> <name> <source-file> [extra manifest lines]
crate() {
  mkdir -p "$1/$2/src"
  : > "$1/$2/src/$3"
  printf '[package]\nname = "%s"\nversion = "1.0.0"\n%b' "$2" "${4:-}" > "$1/$2/Cargo.toml"
}

workspace() {
  mkdir -p "$1"
  printf '[workspace]\nmembers = ["*"]\nresolver = "2"\n' > "$1/Cargo.toml"
}

workspace "$work/current"
crate "$work/current" plain lib.rs
crate "$work/current" mixed lib.rs '[lib]\ncrate-type = ["cdylib", "rlib"]\n'
crate "$work/current" c-only lib.rs '[lib]\ncrate-type = ["cdylib"]\n'
crate "$work/current" binary main.rs
crate "$work/current" private lib.rs 'publish = false\n'
crate "$work/current" added lib.rs
crate "$work/current" gained-library lib.rs
workspace "$work/baseline"
for name in plain mixed c-only binary private; do
  crate "$work/baseline" "$name" lib.rs
done
crate "$work/baseline" gained-library main.rs

run() { (cd "$work/current" && bash "$script" "$1") > "$work/out" 2> "$work/err"; }

run "$work/baseline" || fail "must succeed: $(cat "$work/err")"
[ "$(cat "$work/out")" = "mixed,plain" ] || fail "wrong list: $(cat "$work/out")"
grep -qx 'added is not in the baseline yet, so there is no API to compare' "$work/err" \
  || fail "a skipped new crate must be reported"
grep -qx 'gained-library has no library in the baseline, so there is no API to compare' "$work/err" \
  || fail "a crate that gained its library must be reported"

if run "$work/nowhere"; then fail "an unreadable baseline must fail"; fi
[ -s "$work/out" ] && fail "no list may be printed on failure"

workspace "$work/empty"
crate "$work/empty" unrelated lib.rs
if run "$work/empty"; then fail "an empty list must fail"; fi
grep -qx '::error::no publishable library crate is also in the baseline' "$work/err" \
  || fail "the empty case must say why"
echo "semver-packages: ok"
