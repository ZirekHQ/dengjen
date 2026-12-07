#!/usr/bin/env bash
# Fails unless every crate the workflow publishes already exists on crates.io, because Trusted
# Publishing cannot create a crate. Usage: check-crates-exist.sh [workflow-file]
set -euo pipefail

workflow="${1:-.github/workflows/publish-crates.yaml}"
here="$(dirname "$0")"
crates="$(sed -nE 's/.*bash \.github\/scripts\/publish-crate-if-needed\.sh ([A-Za-z0-9_-]+) .*/\1/p' "$workflow")"
if [ -z "$crates" ]; then
  echo "::error::no published crates found in ${workflow}" >&2
  exit 1
fi

failed=0
count=0
for crate in $crates; do
  count=$((count + 1))
  url="$(bash "$here/crate-index-url.sh" "$crate")"
  status="$(curl -s -o /dev/null -w '%{http_code}' --connect-timeout 10 --max-time 30 --retry 3 \
    -H "User-Agent: dengjen-tts-publish-ci (https://github.com/ZirekHQ/dengjen)" "$url")" || status="${status:-000}"
  case "$status" in
    200) ;;
    404)
      echo "::error::${crate} has never been published to crates.io, see .github/CONTRIBUTING.md#adding-a-published-crate" >&2
      failed=1
      ;;
    *)
      echo "::error::could not tell whether ${crate} exists on crates.io (HTTP ${status})" >&2
      failed=1
      ;;
  esac
done

[ "$failed" -eq 0 ] || exit 1
echo "All ${count} crates exist on crates.io"
