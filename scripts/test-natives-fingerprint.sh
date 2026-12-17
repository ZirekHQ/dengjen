#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail=0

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

sources_hash() { "$work/scripts/natives-fingerprint.sh" --sources | sha256sum | cut -d' ' -f1; }

mkdir -p "$work/scripts" "$work/crates/dengjen/a" "$work/bindings/java"
cd "$work"
cp "$here/natives-fingerprint.sh" "$work/scripts/"
printf '[workspace.package]\nversion = "1.0.0"\n' > "$work/Cargo.toml"
printf 'val nativesVersion = "1.0.1"\n' > "$work/bindings/java/build.gradle.kts"
printf 'old\n' > "$work/bindings/java/natives.fingerprint"
: > "$work/bindings/java/natives-fingerprint-aliases"
manifest ""
git -C "$work" init -q -b main
git -C "$work" -c user.name=t -c user.email=t@example.com add -A
git -C "$work" -c user.name=t -c user.email=t@example.com commit -q -m base
git -C "$work" add -A

base="$(sources_hash)"

manifest '
[dev-dependencies]
edeng = "1"
'
git -C "$work" add -A
check test "$(sources_hash)" = "$base"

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
check test "$(sources_hash)" = "$base"

manifest 'tokio = "1"'
git -C "$work" add -A
check test "$(sources_hash)" != "$base"

manifest '
[dev-dependencies]
edeng = "1"

[build-dependencies]
cc = "1"
'
git -C "$work" add -A
check test "$(sources_hash)" != "$base"

want="::error::bindings/java/natives.fingerprint changed but nativesVersion did not; bump nativesVersion in bindings/java/build.gradle.kts"
printf 'new\n' > "$work/bindings/java/natives.fingerprint"
got="$("$work/scripts/natives-fingerprint.sh" --check-bump HEAD 2>&1 >/dev/null || true)"
check test "$got" = "$want"

printf 'old new\n' > "$work/bindings/java/natives-fingerprint-aliases"
check "$work/scripts/natives-fingerprint.sh" --check-bump HEAD

printf 'older new\n' > "$work/bindings/java/natives-fingerprint-aliases"
if "$work/scripts/natives-fingerprint.sh" --check-bump HEAD 2>/dev/null; then
  echo "FAIL: an alias for a different old fingerprint was accepted" >&2; fail=1
fi

: > "$work/bindings/java/natives-fingerprint-aliases"
printf 'val nativesVersion = "1.0.2"\n' > "$work/bindings/java/build.gradle.kts"
check "$work/scripts/natives-fingerprint.sh" --check-bump HEAD

exit "$fail"
