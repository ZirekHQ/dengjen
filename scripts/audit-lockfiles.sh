#!/usr/bin/env bash
# Runs cargo audit on every tracked Cargo.lock. Usage: audit-lockfiles.sh [cargo-audit args...]
set -euo pipefail

lockfiles="$(git ls-files -- Cargo.lock '*/Cargo.lock')"
if [ -z "$lockfiles" ]; then
  echo "::error::no tracked Cargo.lock found" >&2
  exit 1
fi

failed=0
while IFS= read -r lockfile; do
  echo "== ${lockfile}"
  if ! cargo audit --file "$lockfile" "$@"; then
    echo "::error file=${lockfile}::cargo audit failed for ${lockfile}" >&2
    failed=1
  fi
done <<< "$lockfiles"
exit "$failed"
