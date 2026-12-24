#!/usr/bin/env bash
# Tests scripts/semver-approved.sh with a fake cargo that replays semver-checks output.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/semver-approved.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

mkdir "$work/bin"
cat > "$work/bin/cargo" <<'FAKE'
#!/usr/bin/env bash
echo "$*" > "$FAKE_DIR/args"
cat "$FAKE_DIR/output"
exit "$(cat "$FAKE_DIR/status")"
FAKE
chmod +x "$work/bin/cargo"

# replay <status>, with the tool output on stdin
replay() { echo "$1" > "$work/status"; cat > "$work/output"; }

# approve <line>...
approve() { printf '# a comment\n\n' > "$work/list"; printf '%b\n' "$@" >> "$work/list"; }

run() {
  PATH="$work/bin:$PATH" FAKE_DIR="$work" bash "$script" /base voices,core "$work/list" > "$work/out" 2>&1
}

errors() { grep '^::error::' "$work/out" || true; }

passes() { run || fail "$1: $(cat "$work/out")"; }

# fails <case> <exact error lines>
fails() {
  if run; then fail "$1: must fail"; fi
  [ "$(errors)" = "$2" ] || fail "$1: wrong errors: $(errors)"
}

two_breaks() {
  replay 100 <<'OUT'
    Checking core v5.1.0 -> v5.1.0 (no change; assume patch)
     Checked [   0.011s] 235 checks: 235 pass, 44 skip
     Summary no semver update required
    Checking voices v5.1.0 -> v5.1.0 (no change; assume patch)
     Checked [   0.012s] 235 checks: 233 pass, 2 fail, 1 warn, 44 skip

--- failure enum_variant_added: enum variant added on exhaustive enum ---

Description:
A publicly-visible enum without #[non_exhaustive] has a new variant.

Failed in:
  variant Error:Older in /repo/src/error.rs:12
  variant Error:Older in /repo/src/error.rs:12

--- warning some_warning: not a failure ---

Failed in:
  struct Ignored in /repo/src/lib.rs:1

--- failure struct_missing: pub struct removed or renamed ---

Failed in:
  struct voices::Gone, previously in file /base/src/lib.rs:3

     Summary semver requires new major version: 2 major and 0 minor checks failed
    Finished [   5.962s] voices
OUT
}

variant='voices\tenum_variant_added\tvariant Error:Older\t#1'
removed='voices\tstruct_missing\tstruct voices::Gone\t#2'

two_breaks
approve "$variant" "$removed"
passes "listed breaks"
[ "$(cat "$work/args")" = "semver-checks --baseline-root /base --package voices --package core" ] \
  || fail "wrong arguments: $(cat "$work/args")"

approve "$variant"
fails "unlisted break" '::error::unapproved break: voices struct_missing struct voices::Gone'

approve "$variant" "$removed" 'core\tstruct_missing\tstruct core::Old\t#3'
fails "stale entry" '::error::stale approved break: core struct_missing struct core::Old'

approve 'voices enum_variant_added variant Error:Older #1'
fails "malformed list" "::error::malformed approved break on line 3 of $work/list"

two_breaks
sed -i.bak 's|^  variant Error:Older in /repo/src/error.rs:12$|&\n  variant Error:Older in /repo/src/other.rs:4|' "$work/output"
approve "$variant" "$removed"
fails "same name in two places" '::error::unapproved break: voices enum_variant_added variant Error:Older'
approve "$variant" "$variant" "$removed"
passes "same name listed twice"

replay 100 <<'OUT'
    Checking core v5.1.0 -> v5.1.0 (no change; assume patch)
     Summary no semver update required
    Checking voices v5.1.0 -> v5.1.0 (no change; assume patch)

--- failure shapes: every location form ---

Failed in:
  associated constant A::B, previously at /base/my repo, v1/src/a.rs:1
  method A::c in [ /repo/src/a.rs:2 , /repo/src/b.rs:3 ]
  A::d takes 1 parameters in /base/src/a.rs:4, but now takes 2 parameters in /repo/src/a.rs:5

     Summary semver requires new major version: 1 major and 0 minor checks failed
OUT
approve 'voices\tshapes\tassociated constant A::B\t#1' 'voices\tshapes\tmethod A::c\t#1' \
  'voices\tshapes\tA::d takes 1 parameters, but now takes 2 parameters\t#1'
passes "location shapes"

replay 0 <<'OUT'
    Checking core v5.1.0 -> v5.1.0 (no change; assume patch)
     Summary no semver update required
    Checking voices v5.1.0 -> v5.1.0 (no change; assume patch)
     Summary no semver update required
OUT
approve
passes "no breaks and an empty list"

sed -i.bak '$d' "$work/output"
fails "package without a summary" '::error::cannot read the cargo semver-checks output for voices'

replay 101 <<'OUT'
error: failed to retrieve local crate data
OUT
fails "build error" '::error::cargo semver-checks exited with status 101'

two_breaks
sed -i.bak 's/2 major and 0 minor/3 major and 0 minor/' "$work/output"
approve "$variant" "$removed"
fails "block count differs" '::error::cannot read the cargo semver-checks output for voices'

two_breaks
sed -i.bak '/^  struct voices::Gone/d' "$work/output"
fails "failure without items" '::error::cannot read the cargo semver-checks output for voices'

replay 100 <<'OUT'
something new
OUT
approve
fails "failure status without failures" '::error::cargo semver-checks reported a failure that cannot be read'

rm "$work/list"
fails "missing list" "::error::$work/list does not exist"
echo "semver-approved: ok"
