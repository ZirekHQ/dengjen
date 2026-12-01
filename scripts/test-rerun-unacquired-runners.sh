#!/usr/bin/env bash
# Tests rerun-unacquired-runners.sh against a stand-in gh that serves canned API output.
# shellcheck disable=SC2016 # check() evaluates its single-quoted conditions later.
set -euo pipefail
cd "$(dirname "$0")"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
fail=0
check() { if ! eval "$1"; then echo "FAIL: $2" >&2; fail=1; fi; }

mkdir -p "$tmp/bin" "$tmp/data"
cat > "$tmp/bin/gh" <<'STUB'
#!/usr/bin/env bash
# Serves what the script's --jq filters would print: job ids, then annotation messages.
case "$*" in
  *"-X POST"*"/actions/jobs/"*"/rerun"*)
    id="$(sed -E 's|.*/actions/jobs/([0-9]+)/rerun.*|\1|' <<<"$*")"
    [ "$id" != "${STUB_FAIL_RERUN:-}" ] || { echo "HTTP 403" >&2; exit 1; }
    echo "$id" >> "$STUB_DATA/reruns" ;;
  *"/check-runs/"*"/annotations"*)
    id="$(sed -E 's|.*/check-runs/([0-9]+)/annotations.*|\1|' <<<"$*")"
    [ "$id" != "${STUB_FAIL_ANNOTATIONS:-}" ] || { echo "HTTP 502" >&2; exit 1; }
    cat "$STUB_DATA/ann-$id" 2>/dev/null || true ;;
  *"/actions/runs/"*"/jobs"*) cat "$STUB_DATA/jobs" ;;
  *"/actions/runs/"*) echo "${STUB_CURRENT_ATTEMPT:-$RUN_ATTEMPT}" ;;
  *) echo "unexpected gh call: $*" >&2; exit 2 ;;
esac
STUB
chmod 755 "$tmp/bin/gh"
export STUB_DATA="$tmp/data"

reset() { rm -f "$tmp"/data/*; }
run() {
  env PATH="$tmp/bin:$PATH" GH_TOKEN=x REPO=o/r RUN_ID=77 RUN_ATTEMPT="${ATTEMPT:-1}" "$@" bash ./rerun-unacquired-runners.sh
}
expect_reruns() { # expected-list message
  local got
  got="$(cat "$tmp/data/reruns" 2>/dev/null | sort | tr '\n' ' ')" || true
  if [ "$got" != "$1" ]; then echo "FAIL: $2 (got '$got', want '$1')" >&2; fail=1; fi
}
UNACQUIRED='The job was not acquired by Runner of type hosted even after multiple attempts'

reset
printf '11\n12\n13\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
echo "Process completed with exit code 1." > "$tmp/data/ann-12"
run > /dev/null
expect_reruns "11 " "reruns only the job that never got a runner, not a real failure or an unannotated cancel"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
ATTEMPT=3 run > "$tmp/out"
expect_reruns "" "stops once the attempt cap is reached"
check 'grep -q "attempt 3" "$tmp/out"' "says why it stopped at the cap"

reset
: > "$tmp/data/jobs"
run > /dev/null
expect_reruns "" "does nothing when no job failed or was cancelled"

reset
printf '11\n13\n14\n' > "$tmp/data/jobs"
for id in 11 13 14; do echo "$UNACQUIRED" > "$tmp/data/ann-$id"; done
STUB_FAIL_RERUN=13 run > "$tmp/out" 2>&1
expect_reruns "11 14 " "keeps going when one rerun request is refused"
check 'grep -q "13" "$tmp/out"' "reports the job whose rerun was refused"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
STUB_CURRENT_ATTEMPT=3 run > "$tmp/out"
expect_reruns "" "ignores an event whose attempt was overtaken by a manual rerun"
check 'grep -q "attempt 3" "$tmp/out"' "names the current attempt when it skips a stale event"

reset
printf '11\n13\n14\n' > "$tmp/data/jobs"
for id in 11 13 14; do echo "$UNACQUIRED" > "$tmp/data/ann-$id"; done
if STUB_FAIL_ANNOTATIONS=13 run > "$tmp/out" 2>&1; then
  echo "FAIL: exits 0 although an annotation lookup failed" >&2; fail=1
fi
expect_reruns "11 14 " "checks the other jobs when one annotation lookup fails"
check 'grep -q "13" "$tmp/out"' "reports the job whose annotations could not be read"

if run RUN_ID=abc > /dev/null 2> "$tmp/err"; then
  echo "FAIL: accepts a run id that is not a number" >&2; fail=1
fi

exit "$fail"
