#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export GIT_CONFIG_GLOBAL="$work/gitconfig" GIT_CONFIG_NOSYSTEM=1
git config --global user.name t
git config --global user.email t@t
git config --global init.defaultBranch main

fail() { echo "$1" >&2; exit 1; }

readme() { printf '# go\n\ngo get example.com/go/v5@%s\n' "$1"; }

# A main branch holding <version>, plus a file the publish workflow never generates.
new_remote() {
  git init -q --bare "$work/$1.git"
  git clone -q "$work/$1.git" "$work/$1" 2>/dev/null
  readme "$2" > "$work/$1/README.md"
  echo '{}' > "$work/$1/renovate.json"
  git -C "$work/$1" add -A
  git -C "$work/$1" commit -q -m initial
  git -C "$work/$1" push -q origin HEAD:main
}

# Tags a parentless commit holding a README and <version>.go, as the publish workflow does.
release() {
  local repo="$work/$1" version="$2" blob tree commit
  blob="$(readme "$version" | git -C "$repo" hash-object -w --stdin)"
  tree="$(printf '100644 blob %s\tREADME.md\n100644 blob %s\t%s.go\n' "$blob" "$blob" "$version" |
    git -C "$repo" mktree)"
  commit="$(git -C "$repo" commit-tree "$tree" -m "release: $version")"
  git -C "$repo" push -q origin "$commit:refs/tags/$version"
}

run() {
  local name="$1"
  shift
  rm -rf "$work/$name-ci"
  git clone -q --depth 1 --no-tags "file://$work/$name.git" "$work/$name-ci"
  (cd "$work/$name-ci" && bash "$here/update-go-main.sh" "$@" 2>&1)
}

main_files() { git -C "$work/$1.git" ls-tree --name-only main | tr '\n' ' '; }
main_count() { git -C "$work/$1.git" rev-list --count main; }

assert_eq() { [[ "$1" == "$2" ]] || fail "$3: expected '$2', got '$1'"; }

new_remote latest v0.1.0
echo old > "$work/latest/dropped.go"
git -C "$work/latest" add dropped.go
git -C "$work/latest" commit -q -m dropped
git -C "$work/latest" push -q origin HEAD:main
release latest v1.0.0
assert_eq "$(run latest v1.0.0)" \
  $'::notice::removed from main: dropped.go\nmain now holds v1.0.0' "a release that drops a file"
assert_eq "$(main_files latest)" "README.md renovate.json v1.0.0.go " \
  "main takes the release tree and keeps renovate.json"
assert_eq "$(main_count latest)" 3 "main keeps its history"

assert_eq "$(run latest v1.0.0)" "main already holds v1.0.0" "a re-run"
assert_eq "$(main_count latest)" 3 "a re-run adds no commit"

new_remote older v1.10.0
release older v1.9.0
assert_eq "$(run older v1.9.0)" \
  "::notice::v1.9.0 is older than v1.10.0 -- main stays unchanged" "an older release"
assert_eq "$(main_count older)" 1 "an older release leaves main alone"

new_remote unverified v1.0.0
release unverified v1.1.0
release unverified v9.0.0
run unverified v1.1.0 >/dev/null
assert_eq "$(main_files unverified)" "README.md renovate.json v1.1.0.go " \
  "a higher tag that main does not hold is ignored"

new_remote unmarked v1.0.0
echo '# go' > "$work/unmarked/README.md"
git -C "$work/unmarked" commit -q -a -m unmarked
git -C "$work/unmarked" push -q origin HEAD:main
release unmarked v1.1.0
if out="$(run unmarked v1.1.0)"; then fail "a main without a version must fail"; fi
assert_eq "$out" "::error::main's README.md names no released version" "a main without a version"

if out="$(run unmarked go-v1)"; then fail "a malformed version must fail"; fi
assert_eq "$out" "::error::'go-v1' is not a vX.Y.Z version" "a malformed version"

echo "update-go-main tests passed"
