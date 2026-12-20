#!/usr/bin/env bash
# Tests scripts/sync-lockfiles.sh in a scratch repository with a stub cargo.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/sync-lockfiles.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# The stub logs each call and fails for the manifest named in $work/bad.
mkdir -p "$work/bin" "$work/repo/app/fuzz" "$work/repo/untracked"
cat > "$work/bin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_DIR/calls"
[ "$3" != "$(cat "$STUB_DIR/bad")" ]
STUB
chmod +x "$work/bin/cargo"
git -C "$work/repo" init -q
touch "$work/repo/Cargo.lock" "$work/repo/app/fuzz/Cargo.lock" "$work/repo/untracked/Cargo.lock"
git -C "$work/repo" add Cargo.lock app/fuzz/Cargo.lock

run() {
  : > "$work/calls"
  (cd "$work/repo" && PATH="$work/bin:$PATH" STUB_DIR="$work" bash "$script" "$@") > "$work/out" 2>&1
}

echo none > "$work/bad"
run || fail "the update must pass"
diff <(printf 'metadata --manifest-path %s --format-version 1\n' Cargo.toml app/fuzz/Cargo.toml) "$work/calls" \
  || fail "every tracked lockfile must be updated"

run --check || fail "current lockfiles must pass the check"
diff <(printf 'metadata --manifest-path %s --format-version 1 --locked\n' Cargo.toml app/fuzz/Cargo.toml) "$work/calls" \
  || fail "the check must run every tracked lockfile with --locked"

echo Cargo.toml > "$work/bad"
if run --check; then fail "a stale lockfile must fail the check"; fi
grep -qxF '::error file=Cargo.lock::cargo metadata failed for Cargo.lock; if it is stale, run scripts/sync-lockfiles.sh and commit the result' "$work/out" \
  || fail "the check must name the lockfile and the fix"
diff <(printf 'metadata --manifest-path %s --format-version 1 --locked\n' Cargo.toml app/fuzz/Cargo.toml) "$work/calls" \
  || fail "later lockfiles must still be checked"

if run; then fail "a failed update must fail"; fi
grep -qxF '::error file=Cargo.lock::cargo metadata failed for Cargo.lock; cargo could not update it' "$work/out" \
  || fail "the update must name the lockfile"

if run --chekc; then fail "an unknown argument must fail"; fi
grep -qxF "::error::unknown argument '--chekc'; usage: sync-lockfiles.sh [--check]" "$work/out" \
  || fail "the unknown argument must be named"
[ ! -s "$work/calls" ] || fail "an unknown argument must not run cargo"

git -C "$work/repo" rm -q --cached Cargo.lock app/fuzz/Cargo.lock
if run; then fail "finding no lockfile must fail"; fi
grep -qxF '::error::no tracked Cargo.lock found' "$work/out" || fail "the empty case must say why"
echo "sync-lockfiles: ok"
