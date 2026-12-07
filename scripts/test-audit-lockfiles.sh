#!/usr/bin/env bash
# Tests scripts/audit-lockfiles.sh in a scratch repository with a stub cargo.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/audit-lockfiles.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# The stub logs each call and fails for the lockfile named in $work/bad.
mkdir -p "$work/bin" "$work/repo/app" "$work/repo/untracked"
cat > "$work/bin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_DIR/calls"
[ "$3" != "$(cat "$STUB_DIR/bad")" ]
STUB
chmod +x "$work/bin/cargo"
git -C "$work/repo" init -q
touch "$work/repo/Cargo.lock" "$work/repo/app/Cargo.lock" "$work/repo/untracked/Cargo.lock"
git -C "$work/repo" add Cargo.lock app/Cargo.lock

run() {
  : > "$work/calls"
  (cd "$work/repo" && PATH="$work/bin:$PATH" STUB_DIR="$work" bash "$script" "$@") > "$work/out" 2>&1
}

echo none > "$work/bad"
run --ignore RUSTSEC-0000-0000 || fail "clean lockfiles must pass"
diff <(printf 'audit --file %s --ignore RUSTSEC-0000-0000\n' Cargo.lock app/Cargo.lock) "$work/calls" \
  || fail "every tracked lockfile must be audited, with the arguments passed through"

echo Cargo.lock > "$work/bad"
if run; then fail "a vulnerable lockfile must fail"; fi
grep -qx '::error file=Cargo.lock::cargo audit failed for Cargo.lock' "$work/out" || fail "the lockfile must be named"
grep -q 'app/Cargo.lock' "$work/calls" || fail "later lockfiles must still be audited"

git -C "$work/repo" rm -q --cached Cargo.lock app/Cargo.lock
if run; then fail "finding no lockfile must fail"; fi
grep -qx '::error::no tracked Cargo.lock found' "$work/out" || fail "the empty case must say why"
echo "audit-lockfiles: ok"
