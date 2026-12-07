#!/usr/bin/env bash
# Prints the packages cargo-semver-checks compares, comma-separated.
# Usage: semver-packages.sh <baseline-root>
#
# Left out: publish = false crates (no registry users), crates without a Rust library target
# (binaries and C-only or Python-only libraries have no Rust API), and crates the baseline lacks.
set -euo pipefail

baseline="${1:?usage: semver-packages.sh <baseline-root>}"

metadata() { cargo metadata --no-deps --format-version 1 --manifest-path "$1/Cargo.toml"; }

current="$(metadata . | jq -r '
  .packages[]
  | select(.publish != [])
  | select(any(.targets[].kind[]; . == "lib" or . == "rlib" or . == "proc-macro"))
  | .name' | sort)"
released="$(metadata "$baseline" | jq -r '.packages[].name' | sort)"

comm -23 <(echo "$current") <(echo "$released") |
  sed 's/$/ is not in the baseline yet, so there is no API to compare/' >&2

packages="$(comm -12 <(echo "$current") <(echo "$released") | paste -sd, -)"
if [ -z "$packages" ]; then
  echo "::error::no publishable library crate is also in the baseline" >&2
  exit 1
fi
echo "$packages"
