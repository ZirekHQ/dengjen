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

if [ "$attempt" -ge "$max_attempts" ]; then
  echo "Run $run_id is on attempt $attempt of $max_attempts; not rerunning again."
  exit 0
fi

unacquired() {
  gh api "repos/$repo/check-runs/$1/annotations" --jq '.[].message' | grep -q "$marker"
}

rerun() {
  if gh api -X POST "repos/$repo/actions/jobs/$1/rerun" >/dev/null; then
    echo "Reran job $1: GitHub never gave it a runner."
  else
    echo "::warning::Could not rerun job $1"
  fi
}

jobs="$(gh api "repos/$repo/actions/runs/$run_id/jobs?per_page=100" --paginate \
  --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled") | .id')"

for id in $jobs; do
  if unacquired "$id"; then
    rerun "$id"
  fi
done
