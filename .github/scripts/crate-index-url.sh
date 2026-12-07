#!/usr/bin/env bash
# Prints the sparse-index URL of a crate. Usage: crate-index-url.sh <crate-name>
set -euo pipefail

name="${1:?usage: crate-index-url.sh <crate-name>}"
name="$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]')"
case "${#name}" in
  1) prefix="1" ;;
  2) prefix="2" ;;
  3) prefix="3/${name:0:1}" ;;
  *) prefix="${name:0:2}/${name:2:2}" ;;
esac
echo "https://index.crates.io/${prefix}/${name}"
