#!/usr/bin/env bash
# Brings every tracked Cargo.lock in line with its manifests. Locked versions that still fit stay.
# Usage: sync-lockfiles.sh [--check]   (--check changes nothing and fails when a file is stale)
set -euo pipefail

args=(--format-version 1)
hint="cargo could not update it"
case "${1:-}" in
  "") ;;
  --check)
    args+=(--locked)
    hint="if it is stale, run scripts/sync-lockfiles.sh and commit the result"
    ;;
  *)
    echo "::error::unknown argument '$1'; usage: sync-lockfiles.sh [--check]" >&2
    exit 2
    ;;
esac

lockfiles="$(git ls-files -- Cargo.lock '*/Cargo.lock')"
if [ -z "$lockfiles" ]; then
  echo "::error::no tracked Cargo.lock found" >&2
  exit 1
fi

failed=0
while IFS= read -r lockfile; do
  echo "== ${lockfile}"
  if ! cargo metadata --manifest-path "${lockfile%.lock}.toml" "${args[@]}" >/dev/null; then
    echo "::error file=${lockfile}::cargo metadata failed for ${lockfile}; ${hint}" >&2
    failed=1
  fi
done <<< "$lockfiles"
exit "$failed"
