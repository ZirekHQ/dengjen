#!/usr/bin/env bash
# Tests .github/scripts/check-crates-exist.sh against a stub curl that answers per crate name.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
script="$repo/.github/scripts/check-crates-exist.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# The stub logs each URL and prints the status listed for its crate in $work/statuses, else 200.
mkdir -p "$work/bin"
cat > "$work/bin/curl" <<'STUB'
#!/usr/bin/env bash
url="${*: -1}"
echo "$url" >> "$STUB_DIR/calls"
status="$(awk -v c="${url##*/}" '$1 == c { print $2 }' "$STUB_DIR/statuses")"
if [ "$status" = DOWN ]; then printf '000'; exit 7; fi
printf '%s' "${status:-200}"
STUB
chmod +x "$work/bin/curl"

cat > "$work/publish.yaml" <<'YAML'
      - name: publish tier 1
        run: |
          bash .github/scripts/publish-crate-if-needed.sh alpha-crate "$VERSION"
          bash .github/scripts/publish-crate-if-needed.sh abc "$VERSION"
      - name: publish tier 2
        run: bash .github/scripts/publish-crate-if-needed.sh gamma-crate "$VERSION"
      # publish-crate-if-needed.sh skips a crate crates.io already has
YAML

run() {
  : > "$work/calls"
  PATH="$work/bin:$PATH" STUB_DIR="$work" bash "$script" "$@" > "$work/out" 2>&1
}
expect_out() { diff <(printf '%s\n' "$@") "$work/out" || fail "unexpected output"; }

: > "$work/statuses"
run "$work/publish.yaml" || fail "existing crates must pass"
expect_out "All 3 crates exist on crates.io"
diff <(printf '%s\n' https://index.crates.io/al/ph/alpha-crate https://index.crates.io/3/a/abc \
  https://index.crates.io/ga/mm/gamma-crate) "$work/calls" || fail "unexpected index URLs"
[ "$(bash "$repo/.github/scripts/crate-index-url.sh" MyCrate)" = https://index.crates.io/my/cr/mycrate ] \
  || fail "the index path must be lowercase"

printf 'alpha-crate 404\ngamma-crate 404\n' > "$work/statuses"
if run "$work/publish.yaml"; then fail "a never-published crate must fail"; fi
hint="has never been published to crates.io, see .github/CONTRIBUTING.md#adding-a-published-crate"
expect_out "::error::alpha-crate $hint" "::error::gamma-crate $hint"

printf 'abc 503\n' > "$work/statuses"
if run "$work/publish.yaml"; then fail "an unexpected status must fail"; fi
expect_out "::error::could not tell whether abc exists on crates.io (HTTP 503)"

printf 'abc DOWN\n' > "$work/statuses"
if run "$work/publish.yaml"; then fail "an unreachable index must fail"; fi
expect_out "::error::could not tell whether abc exists on crates.io (HTTP 000)"

printf 'name: empty\n' > "$work/empty.yaml"
if run "$work/empty.yaml"; then fail "a workflow that publishes nothing must fail"; fi
expect_out "::error::no published crates found in $work/empty.yaml"

: > "$work/statuses"
run "$repo/.github/workflows/publish-crates.yaml" || fail "the real workflow must parse"
for crate in dengjen-audio-ops dengjen-voice-loader libdengjen; do
  grep -q "/${crate}\$" "$work/calls" || fail "the real workflow must include ${crate}"
done
echo "check-crates-exist: ok"
