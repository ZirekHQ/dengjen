#!/usr/bin/env bash
# Commits the tree of one release tag on top of the Go repository's main branch, keeping main's
# renovate.json. Run in a clone of it. No-op if main is newer; fails if main's README has no version.
set -euo pipefail

version="${1:?usage: scripts/update-go-main.sh <vX.Y.Z>}"
pattern='^v[0-9]+\.[0-9]+\.[0-9]+$'

if [[ ! "$version" =~ $pattern ]]; then
  echo "::error::'${version}' is not a vX.Y.Z version" >&2
  exit 1
fi

git fetch --quiet --no-tags origin main "+refs/tags/${version}:refs/tags/${version}"

# Tags are not compared: a tag can exist before its release is verified, and is then deleted.
readme="$(git show origin/main:README.md)"
current="$(sed -n 's/^go get [^ ]*@\(v[0-9.]*\)$/\1/p' <<<"$readme")"
if [[ ! "$current" =~ $pattern ]]; then
  echo "::error::main's README.md names no released version" >&2
  exit 1
fi
if [[ "$(printf '%s\n' "$current" "$version" | sort -V | tail -n 1)" != "$version" ]]; then
  echo "::notice::${version} is older than ${current} -- main stays unchanged"
  exit 0
fi

tree="$(git rev-parse "refs/tags/${version}^{tree}")"
kept="$(git ls-tree origin/main -- renovate.json)"
if [[ -n "$kept" ]]; then
  entries="$(git ls-tree "$tree" | awk -F'\t' '$2 != "renovate.json"')"
  tree="$(printf '%s\n' "$entries" "$kept" | git mktree)"
fi

if [[ "$(git rev-parse 'origin/main^{tree}')" == "$tree" ]]; then
  echo "main already holds ${version}"
  exit 0
fi

removed="$(git diff --name-only --no-renames --diff-filter=D origin/main "$tree" | paste -sd ' ' -)"
if [[ -n "$removed" ]]; then
  echo "::notice::removed from main: ${removed}"
fi

commit="$(git commit-tree "$tree" -p origin/main -m "release: ${version}")"
git push --quiet origin "${commit}:refs/heads/main"
echo "main now holds ${version}"
