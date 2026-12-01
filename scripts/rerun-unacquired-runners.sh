#!/usr/bin/env bash
# Reruns the jobs of a finished workflow run that GitHub never gave a runner. A real failure and a
# job cancelled by a person or by a newer push carry no such annotation and stay untouched.
# Needs GH_TOKEN (actions: write, checks: read), REPO, RUN_ID and RUN_ATTEMPT; MAX_ATTEMPTS is 3.
set -euo pipefail

repo="${REPO:?REPO is required}"
run_id="${RUN_ID:?RUN_ID is required}"
attempt="${RUN_ATTEMPT:?RUN_ATTEMPT is required}"
max_attempts="${MAX_ATTEMPTS:-3}"
marker='not acquired by Runner'

[[ $run_id =~ ^[0-9]+$ && $attempt =~ ^[0-9]+$ && $max_attempts =~ ^[0-9]+$ ]] \
  || { echo "::error::RUN_ID, RUN_ATTEMPT and MAX_ATTEMPTS must be numbers" >&2; exit 1; }

# CI's concurrency group is its workflow plus github.ref: refs/pull/N/merge for a pull request event,
# refs/heads/<branch> for push, dispatch and the rest. runkey names that group for one run.
runkey='def runkey: if (.event | startswith("pull_request")) then "pr:\(.pull_requests[0].number // "\(.head_repository.full_name):\(.head_branch)")" else "ref:\(.head_branch)" end;'

info="$(gh api "repos/$repo/actions/runs/$run_id" --jq "$runkey [.run_attempt, .workflow_id, .head_branch, runkey, .created_at] | @tsv")"
IFS=$'\t' read -r current workflow branch key created <<<"$info"

# The event's attempt is stale when a person reran the run while the event waited in the queue.
if [ "$current" != "$attempt" ] || [ "$current" -ge "$max_attempts" ]; then
  echo "Run $run_id is on attempt $current (event said $attempt) of $max_attempts; not rerunning."
  exit 0
fi

# Returns 0 for a match, 1 for no match, 2 when the annotations could not be read.
unacquired() {
  local messages
  messages="$(gh api "repos/$repo/check-runs/$1/annotations" --jq '.[].message')" || return 2
  grep -q "$marker" <<<"$messages"
}

# A per-job rerun starts a new attempt, and GitHub refuses a second per-job rerun from the old one,
# so the whole run's failed jobs go back in one request.
rerun_failed_jobs() {
  if gh api -X POST "repos/$repo/actions/runs/$run_id/rerun-failed-jobs" >/dev/null; then
    echo "Reran the failed jobs of run $run_id: GitHub never gave $1 of them a runner."
  else
    echo "::error::Could not rerun the failed jobs of run $run_id"
    return 1
  fi
}

jobs="$(gh api "repos/$repo/actions/runs/$run_id/jobs?per_page=100" --paginate \
  --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled") | .id')"

unread=0
stuck=0
for id in $jobs; do
  status=0
  unacquired "$id" || status=$?
  case "$status" in
    0) stuck=$((stuck + 1)) ;;
    2) echo "::error::Could not read the annotations of job $id"; unread=1 ;;
  esac
done
[ "$stuck" -eq 0 ] && exit "$unread"

# Rerunning an older run joins its concurrency group and would cancel the newer push's run. The lookup
# comes last, to shrink the gap before the POST, and reads every run created since this one so other
# pull requests on the branch cannot push the match off a page.
newest="$(gh api -X GET "repos/$repo/actions/workflows/$workflow/runs" --paginate \
  -f branch="$branch" -f created=">=$created" -f per_page=100 \
  | jq -rs --arg key "$key" "$runkey"' [.[].workflow_runs[] | select(runkey == $key)] | first | .id // "none"')"
if [ "$newest" != "$run_id" ]; then
  echo "Run $run_id was superseded; the newest run is $newest. Not rerunning."
  exit "$unread"
fi
rerun_failed_jobs "$stuck" || unread=1
exit "$unread"
