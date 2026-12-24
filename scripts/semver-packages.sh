#!/usr/bin/env bash
# Prints the packages cargo-semver-checks compares, comma-separated.
# Usage: semver-packages.sh <baseline-root>
#
# Left out: publish = false crates (no registry users), crates without a Rust library target
# (binaries and C-only or Python-only libraries have no Rust API), crates the baseline lacks, and
# crates whose baseline version has no Rust library target.
set -euo pipefail

baseline="${1:?usage: semver-packages.sh <baseline-root>}"

metadata() { cargo metadata --no-deps --format-version 1 --manifest-path "$1/Cargo.toml"; }

libraries() {
  jq -r '.packages[]
    | select(any(.targets[].kind[]; . == "lib" or . == "rlib" or . == "proc-macro"))
    | .name' | sort
}

current="$(metadata . | jq '.packages |= map(select(.publish != []))' | libraries)"
baseline_metadata="$(metadata "$baseline")"
released="$(jq -r '.packages[].name' <<< "$baseline_metadata" | sort)"
released_libraries="$(libraries <<< "$baseline_metadata")"

comm -23 <(echo "$current") <(echo "$released") |
  sed 's/$/ is not in the baseline yet, so there is no API to compare/' >&2
comm -12 <(echo "$current") <(comm -23 <(echo "$released") <(echo "$released_libraries")) |
  sed 's/$/ has no library in the baseline, so there is no API to compare/' >&2

packages="$(comm -12 <(echo "$current") <(echo "$released_libraries") | paste -sd, -)"
if [ -z "$packages" ]; then
  echo "::error::no publishable library crate is also in the baseline" >&2
  exit 1
fi
echo "$packages"
