#!/usr/bin/env bash




















set -euo pipefail

new_version="${1:?usage: scripts/bump-version.sh <new-version>}"
if ! echo "$new_version" | grep -qE '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'; then
  echo "::error::'${new_version}' doesn't look like a semver version (X.Y.Z)" >&2
  exit 1
fi

repo_root="$(git rev-parse --show-toplevel)"
cd "$repo_root"

old_version="$(awk '/^\[workspace\.package\]/{f=1;next} /^\[/{f=0} f && /^version = /{gsub(/version = "|"/,""); print; exit}' Cargo.toml)"
if [ -z "$old_version" ]; then
  echo "::error::Couldn't find [workspace.package].version in Cargo.toml" >&2
  exit 1
fi






escaped_old="${old_version//./\\.}"
awk -v old="version = \"${old_version}\"" -v new="version = \"${new_version}\"" \
  '!done && $0 == old {print new; done=1; next} {print}' Cargo.toml > Cargo.toml.tmp
mv Cargo.toml.tmp Cargo.toml
sed -i.bak "/path = \"crates\//s/version = \"${escaped_old}\"/version = \"${new_version}\"/" Cargo.toml
rm -f Cargo.toml.bak



sed -i.bak "s/version = \"${escaped_old}\", default-features = false }\$/version = \"${new_version}\", default-features = false }/" crates/frontends/python/Cargo.toml
rm -f crates/frontends/python/Cargo.toml.bak
sed -i.bak "/path = \"..\/models\/piper\"/s/version = \"${escaped_old}\"/version = \"${new_version}\"/" crates/dengjen/loader/Cargo.toml
rm -f crates/dengjen/loader/Cargo.toml.bak









# The new release tag contains the approved breaks, and semver-checks fails on stale entries.
sed -i.bak '/^#/!d' .github/semver-approved-breaks.tsv
rm -f .github/semver-approved-breaks.tsv.bak

# Updates every lock file without compiling, so no dependency code runs in the release job.
# apps/linux and the fuzz crates are their own workspaces and name the workspace version too.
bash scripts/sync-lockfiles.sh

echo "Bumped ${old_version} -> ${new_version}:"
git diff --stat -- Cargo.toml Cargo.lock '*/Cargo.lock' crates/frontends/python/Cargo.toml crates/dengjen/loader/Cargo.toml .github/semver-approved-breaks.tsv
