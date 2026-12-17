#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail=0
script="$work/scripts/natives-fingerprint.sh"
out="$work/sources.out"

check() {
  if ! "$@"; then echo "FAIL: $*" >&2; fail=1; fi
}

manifest() {
  cat > "$work/crates/dengjen/a/Cargo.toml" <<EOF
[package]
name = "a"
version = "1.0.0"

[dependencies]
serde = "1"
$1
[features]
default = []
EOF
}

git_commit() { git -C "$work" -c user.name=t -c user.email=t@example.com commit -q "$@"; }

snapshot() {
  "$script" --sources > "$out"
  sha256sum "$out" | cut -d' ' -f1 > "$work/sources.hash"
}

hash_is() { [ "$(cat "$work/sources.hash")" = "$base" ] || { echo "FAIL: the sources hash changed" >&2; fail=1; }; }
hash_differs() { [ "$(cat "$work/sources.hash")" != "$base" ] || { echo "FAIL: the sources hash did not change" >&2; fail=1; }; }
present() { grep -qxF -- "$1" "$out" || { echo "FAIL: sources lack '$1'" >&2; fail=1; }; }
absent() { ! grep -qF -- "$1" "$out" || { echo "FAIL: sources hold '$1'" >&2; fail=1; }; }

bump_message() { { "$script" --check-bump "$1" > /dev/null; } 2>&1 || true; }
bump_error() { echo "::error::bindings/java/$1.fingerprint changed but $2 did not; bump $2 in bindings/java/build.gradle.kts"; }

mkdir -p "$work/scripts" "$work/crates/dengjen/a" "$work/bindings/java"
cd "$work"
git init -q -b main
git_commit --allow-empty -m root
git branch root
cp "$here/natives-fingerprint.sh" "$work/scripts/"
printf '[workspace.package]\nversion = "1.0.0"\n' > "$work/Cargo.toml"
printf 'val nativesVersion = "1.0.1"\nval sttNativesVersion = "2.0.1"\n' > "$work/bindings/java/build.gradle.kts"
printf 'old\n' > "$work/bindings/java/natives.fingerprint"
printf 'stt-old\n' > "$work/bindings/java/stt-natives.fingerprint"
: > "$work/bindings/java/natives-fingerprint-aliases"
manifest ""
git -C "$work" add -A
git_commit -m base

snapshot
base="$(cat "$work/sources.hash")"
present 'serde = "1"'

manifest '
[dev-dependencies]
edeng = "1"
'
git -C "$work" add -A
snapshot
hash_is
absent 'edeng'

manifest "
[target.'cfg(unix)'.dev-dependencies]
tempfile = \"3\"

[dev-dependencies.edeng-kmr]
version = \"1\"
features = [\"x\"]

[target.x86_64-unknown-linux-gnu.dev-dependencies.other]
version = \"2\"
"
git -C "$work" add -A
snapshot
hash_is
absent 'tempfile'
absent 'edeng-kmr'
absent 'other'

manifest '
  [dev-dependencies]
  indented = "1"

[ dev-dependencies ]
spaced = "1"
'
git -C "$work" add -A
snapshot
hash_is
absent 'indented'
absent 'spaced'

manifest '
["dev-dependencies"]
quoted = "1"

[dev-dependencies . dotted]
version = "1"

[target."cfg(unix)".dev-dependencies]
targeted = "1"
'
git -C "$work" add -A
snapshot
hash_is
absent 'quoted'
absent 'dotted'
absent 'targeted'

manifest 'tokio = "1"'
git -C "$work" add -A
snapshot
hash_differs
present 'tokio = "1"'

manifest '
[dev-dependencies]
edeng = "1"

[build-dependencies]
cc = "1"
'
git -C "$work" add -A
snapshot
hash_differs
present '[build-dependencies]'
present 'cc = "1"'
absent 'edeng'

printf 'new\n' > "$work/bindings/java/natives.fingerprint"
check test "$(bump_message HEAD)" = "$(bump_error natives nativesVersion)"

printf 'old new\n' > "$work/bindings/java/natives-fingerprint-aliases"
check "$script" --check-bump HEAD

printf 'older new\n' > "$work/bindings/java/natives-fingerprint-aliases"
check test "$(bump_message HEAD)" = "$(bump_error natives nativesVersion)"

printf 'old newer\n' > "$work/bindings/java/natives-fingerprint-aliases"
check test "$(bump_message HEAD)" = "$(bump_error natives nativesVersion)"

: > "$work/bindings/java/natives-fingerprint-aliases"
printf 'val nativesVersion = "1.0.2"\nval sttNativesVersion = "2.0.1"\n' > "$work/bindings/java/build.gradle.kts"
check "$script" --check-bump HEAD

git -C "$work" checkout -q -- bindings/java
printf 'stt-new\n' > "$work/bindings/java/stt-natives.fingerprint"
check test "$(NATIVES_KIND=stt bump_message HEAD)" = "$(bump_error stt-natives sttNativesVersion)"

printf 'stt-old stt-new\n' > "$work/bindings/java/natives-fingerprint-aliases"
check env NATIVES_KIND=stt "$script" --check-bump HEAD

: > "$work/bindings/java/natives-fingerprint-aliases"
printf 'val nativesVersion = "1.0.1"\nval sttNativesVersion = "2.0.2"\n' > "$work/bindings/java/build.gradle.kts"
check env NATIVES_KIND=stt "$script" --check-bump HEAD

git -C "$work" checkout -q -- bindings/java
printf 'new\n' > "$work/bindings/java/natives.fingerprint"
check test "$(bump_message root)" = "::error::cannot read bindings/java/build.gradle.kts at root"

rm "$work/bindings/java/natives-fingerprint-aliases"
check test "$(bump_message HEAD)" = "::error::cannot read bindings/java/natives-fingerprint-aliases"

: > "$work/bindings/java/natives-fingerprint-aliases"
rm "$work/bindings/java/build.gradle.kts"
check test "$(bump_message HEAD)" = "::error::cannot read bindings/java/build.gradle.kts"

check test "$(bump_message no-such-ref)" = "::error::cannot resolve the base ref no-such-ref"

check test "$(NATIVES_KIND=other "$script" --check-bump HEAD 2>&1 > /dev/null || true)" = "unknown NATIVES_KIND 'other'"

exit "$fail"
