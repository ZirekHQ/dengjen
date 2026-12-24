#!/usr/bin/env bash
# Runs cargo semver-checks and compares its failures with the approved breaks.
# Usage: semver-approved.sh <baseline-root> <comma-separated-packages> [list-file]
#
# A list line is crate<TAB>lint<TAB>item<TAB>pull-request, where item is a line under the
# "Failed in:" heading without its source location. Fails on a failure that is not listed, on a listed one that no
# longer occurs, and on output it cannot read.
set -euo pipefail
# sort and comm must use one collation.
export LC_ALL=C

usage="usage: semver-approved.sh <baseline-root> <packages> [list-file]"
baseline="${1:?$usage}"
packages="${2:?$usage}"
list="${3:-.github/semver-approved-breaks.tsv}"

die() { echo "::error::$*"; exit 1; }

[ -f "$list" ] || die "$list does not exist"
bad_line="$(awk -F'\t' '!/^(#|$)/ && (NF != 4 || !$1 || !$2 || !$3 || !$4) { print NR; exit }' "$list")"
[ -z "$bad_line" ] || die "malformed approved break on line $bad_line of $list"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

arguments=()
IFS=, read -ra names <<< "$packages"
for name in "${names[@]}"; do arguments+=(--package "$name"); done

status=0
CARGO_TERM_COLOR=never cargo semver-checks --baseline-root "$baseline" "${arguments[@]}" 2>&1 |
  tee "$work/log" || status=$?
# 100 is the tool's status for failed lints; any other failure means it did not finish.
[ "$status" = 0 ] || [ "$status" = 100 ] || die "cargo semver-checks exited with status $status"

# Prints one tab-separated "crate lint item" line per failed item. Writes a crate to "unread" when
# its failures cannot all be matched with its summary count, and to "summarised" otherwise.
: > "$work/summarised"
awk -v unread="$work/unread" -v summarised="$work/summarised" '
  $1 == "Checking" { crate = $2; blocks = 0; lint = ""; next }
  /^--- / {
    if (lint != "" && !items) print crate > unread
    lint = ""; listing = 0
    if ($2 == "failure") { lint = $3; sub(/:$/, "", lint); blocks++; items = 0 }
    next
  }
  $1 == "Summary" {
    declared = -1
    if (/no semver update required/) declared = 0
    else if (match($0, /[0-9]+ major and [0-9]+ minor checks? failed/)) {
      split(substr($0, RSTART, RLENGTH), words, " ")
      declared = words[1] + words[4]
    }
    if (declared != blocks || (lint != "" && !items)) print crate > unread
    else print crate > summarised
    lint = ""; listing = 0; blocks = 0
    next
  }
  lint != "" && /^Failed in:/ { listing = 1; next }
  # A re-export repeats a line; the same name at another location is another item.
  listing && /^  [^ ]/ && !seen[crate, lint, $0]++ {
    item = substr($0, 3)
    gsub(/,? (previously )?(in|at) \[[^]]*:[0-9]+[^]]*\]/, "", item)
    gsub(/,? (previously )?(in|at)( file)? \/[^ ,]+:[0-9]+/, "", item)
    print crate "\t" lint "\t" item
    items++
  }
' "$work/log" > "$work/items"

if [ -s "$work/unread" ]; then
  die "cannot read the cargo semver-checks output for $(sort -u "$work/unread" | paste -sd, -)"
fi
[ "$status" = 0 ] || [ -s "$work/items" ] ||
  die "cargo semver-checks reported a failure that cannot be read"
for name in "${names[@]}"; do
  grep -qxF -- "$name" "$work/summarised" || die "cannot read the cargo semver-checks output for $name"
done

# Keep duplicates: each occurrence of an item needs its own list line.
sort "$work/items" > "$work/found"
{ grep -v -e '^#' -e '^$' "$list" || true; } | cut -f1-3 | sort > "$work/approved"

comm -23 "$work/found" "$work/approved" | tr '\t' ' ' |
  sed 's/^/::error::unapproved break: /' > "$work/errors"
comm -13 "$work/found" "$work/approved" | tr '\t' ' ' |
  sed 's/^/::error::stale approved break: /' >> "$work/errors"
cat "$work/errors"
[ ! -s "$work/errors" ]
