#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() { echo "FAIL: $*"; exit 1; }
run() { ASSETS="$work/assets" "$here/package-espeak-data.sh" "$@" 2>&1; }

mkdir -p "$work/data/espeak-ng-data/lang"
echo tab > "$work/data/espeak-ng-data/phontab"
echo ku > "$work/data/espeak-ng-data/lang/ku"

run "$work/data" >/dev/null || fail "packaging valid data should pass"
zip="$work/assets/dengjen/espeak-ng-data.zip"
listing="$(unzip -Z1 "$zip" | LC_ALL=C sort | tr '\n' ' ')"
[ "$listing" = "espeak-ng-data/lang/ku espeak-ng-data/phontab " ] || fail "unexpected entries: $listing"
digest="$(sha256sum "$zip" | cut -d' ' -f1)"
[ "$(cat "$work/assets/dengjen/espeak-ng-data.sha256")" = "$digest" ] || fail "digest does not match the zip"

rm "$work/data/espeak-ng-data/phontab"
if out="$(run "$work/data")"; then fail "data without phontab should fail"; fi
[ "$out" = "package-espeak-data: no espeak-ng-data/phontab under '$work/data'" ] || fail "unexpected message: $out"

echo "ok"
