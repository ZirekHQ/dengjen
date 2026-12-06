#!/usr/bin/env bash
# Packs <data-parent>/espeak-ng-data into the tts module's assets, with the digest that names the
# directory the app unpacks it to.
#   package-espeak-data.sh <data-parent>
set -euo pipefail
parent="${1:?usage: package-espeak-data.sh <data-parent>}"
assets="${ASSETS:-$(cd "$(dirname "$0")/.." && pwd)/tts/src/main/assets}"
if [ ! -f "$parent/espeak-ng-data/phontab" ]; then
  echo "package-espeak-data: no espeak-ng-data/phontab under '$parent'" >&2
  exit 1
fi
mkdir -p "$assets/dengjen"
out="$(cd "$assets/dengjen" && pwd)"
rm -f "$out/espeak-ng-data.zip"
(cd "$parent" && find espeak-ng-data -type f | LC_ALL=C sort | zip -q -X -9 "$out/espeak-ng-data.zip" -@)
sha256sum "$out/espeak-ng-data.zip" | cut -d' ' -f1 > "$out/espeak-ng-data.sha256"
