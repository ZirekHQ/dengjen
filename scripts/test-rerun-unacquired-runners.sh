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
# Any call the script should not make, such as a per-job rerun, reaches the last branch and fails.
case "$*" in
  *"-X POST"*"/actions/runs/"*"/rerun-failed-jobs"*)
    [ -z "${STUB_FAIL_RERUN:-}" ] || { echo "HTTP 403" >&2; exit 1; }
    echo run >> "$STUB_DATA/reruns" ;;
  *"/check-runs/"*"/annotations"*)
    id="$(sed -E 's|.*/check-runs/([0-9]+)/annotations.*|\1|' <<<"$*")"
    [ "$id" != "${STUB_FAIL_ANNOTATIONS:-}" ] || { echo "HTTP 502" >&2; exit 1; }
    cat "$STUB_DATA/ann-$id" 2>/dev/null || true ;;
  *"/actions/runs/"*"/jobs"*) cat "$STUB_DATA/jobs" ;;
  *"/actions/workflows/"*"/runs"*) cat "$STUB_DATA/runs" 2>/dev/null || echo "$RUN_77" ;;
  *"/actions/runs/"*) printf '%s\t%s\t%s\t%s\t%s\n' "${STUB_CURRENT_ATTEMPT:-$RUN_ATTEMPT}" 5 feat/x "${STUB_MY_KEY:-pr:12}" 2026-12-01T10:00:00Z ;;
  *) echo "unexpected gh call: $*" >&2; exit 2 ;;
esac
STUB
chmod 755 "$tmp/bin/gh"
export STUB_DATA="$tmp/data"
# Newest-first run lists as the workflow runs API returns them.
export RUN_77='{"workflow_runs":[{"id":77,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":12}]}]}'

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
expect_reruns "run " "reruns the run when one failed job never got a runner, even beside a real failure"

reset
printf '12\n13\n' > "$tmp/data/jobs"
echo "Process completed with exit code 1." > "$tmp/data/ann-12"
run > /dev/null
expect_reruns "" "leaves a run alone when no failed job was left without a runner"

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
run > "$tmp/out" 2>&1
expect_reruns "run " "sends one rerun request however many failed jobs never got a runner"
check 'grep -q "3 of them" "$tmp/out"' "reports how many jobs never got a runner"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
if STUB_FAIL_RERUN=1 run > "$tmp/out" 2>&1; then
  echo "FAIL: exits 0 although the rerun request was refused" >&2; fail=1
fi
check 'grep -q "Could not rerun" "$tmp/out"' "reports a refused rerun request"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
STUB_CURRENT_ATTEMPT=3 run > "$tmp/out"
expect_reruns "" "ignores an event whose attempt was overtaken by a manual rerun"
check 'grep -q "attempt 3" "$tmp/out"' "names the current attempt when it skips a stale event"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
echo '{"workflow_runs":[{"id":78,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":12}]},{"id":77,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":12}]}]}' > "$tmp/data/runs"
run > "$tmp/out"
expect_reruns "" "leaves a run alone when a newer run exists for the same pull request"
check 'grep -q "newest run is 78" "$tmp/out"' "names the newer run when it skips a superseded one"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
echo '{"workflow_runs":[{"id":78,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":13}]},{"id":77,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":12}]}]}' > "$tmp/data/runs"
run > /dev/null
expect_reruns "run " "ignores a newer run of another pull request that shares the source branch"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
echo '{"workflow_runs":[{"id":78,"event":"pull_request","head_branch":"main","head_repository":{"full_name":"bob/r"},"pull_requests":[]},{"id":77,"event":"pull_request","head_branch":"main","head_repository":{"full_name":"alice/r"},"pull_requests":[]}]}' > "$tmp/data/runs"
STUB_MY_KEY=pr:alice/r:main run > /dev/null
expect_reruns "run " "tells apart fork pull requests that report no pull request number and share a branch name"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
{
  echo '{"workflow_runs":[{"id":80,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":13}]}]}'
  echo '{"workflow_runs":[{"id":78,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":12}]},{"id":77,"event":"pull_request","head_branch":"feat/x","pull_requests":[{"number":12}]}]}'
} > "$tmp/data/runs"
run > "$tmp/out"
expect_reruns "" "finds a newer run of the same pull request on a later result page"
check 'grep -q "newest run is 78" "$tmp/out"' "names the newer run found on the later page"

reset
printf '11\n' > "$tmp/data/jobs"
echo "$UNACQUIRED" > "$tmp/data/ann-11"
echo '{"workflow_runs":[{"id":78,"event":"push","head_branch":"main","pull_requests":[]},{"id":77,"event":"workflow_dispatch","head_branch":"main","pull_requests":[]}]}' > "$tmp/data/runs"
STUB_MY_KEY=ref:main run > "$tmp/out"
expect_reruns "" "counts a newer push run as superseding a dispatch run on the same ref"

reset
printf '11\n13\n14\n' > "$tmp/data/jobs"
for id in 11 13 14; do echo "$UNACQUIRED" > "$tmp/data/ann-$id"; done
if STUB_FAIL_ANNOTATIONS=13 run > "$tmp/out" 2>&1; then
  echo "FAIL: exits 0 although an annotation lookup failed" >&2; fail=1
fi
expect_reruns "run " "still reruns for the jobs it could read when one annotation lookup fails"
check 'grep -q "annotations of job 13" "$tmp/out"' "reports the job whose annotations could not be read"

if run RUN_ID=abc > /dev/null 2> "$tmp/err"; then
  echo "FAIL: accepts a run id that is not a number" >&2; fail=1
fi

exit "$fail"
