#!/usr/bin/env bash
# Tests install-speechd-user.sh against stand-in .deb files. Needs dpkg-deb; run as a normal user.
# shellcheck disable=SC2016 # check() evaluates its single-quoted conditions later.
set -euo pipefail
cd "$(dirname "$0")"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
fail=0
check() { if ! eval "$1"; then echo "FAIL: $2" >&2; fail=1; fi; }

case "$(uname -m)" in aarch64 | arm64) arch=arm64 ;; *) arch=amd64 ;; esac

# Builds a .deb from a staged tree with the given files.
make_deb() {
  local name="$1" root="$tmp/stage-$1"
  mkdir -p "$root/DEBIAN"
  printf 'Package: %s\nVersion: 9.9.9-1\nArchitecture: %s\nMaintainer: test <t@example.com>\nDescription: test\n' \
    "$name" "$arch" > "$root/DEBIAN/control"
  dpkg-deb --root-owner-group --build "$root" "$tmp/debs/${name}_9.9.9-1_$arch.deb" >/dev/null
}
mkdir -p "$tmp/debs"
sd="$tmp/stage-dengjen-speechd/usr/lib/speech-dispatcher-modules"
mkdir -p "$sd/espeak-ng-data" "$tmp/stage-dengjen-speechd/etc/speech-dispatcher/modules"
printf '#!/bin/sh\necho module\n' > "$sd/sd_dengjen"; chmod 755 "$sd/sd_dengjen"
: > "$sd/espeak-ng-data/phontab"
echo '# sd_dengjen has no module options.' > "$tmp/stage-dengjen-speechd/etc/speech-dispatcher/modules/dengjen.conf"
make_deb dengjen-speechd
cli="$tmp/stage-dengjen/usr/lib/dengjen"
mkdir -p "$cli/espeak-ng-data"
# The stand-in voice manager records how it was called.
printf '#!/bin/sh\necho "$*" >> "$HOME/cli.calls"\n' > "$cli/dengjen"; chmod 755 "$cli/dengjen"
: > "$cli/espeak-ng-data/phontab"
make_deb dengjen

# The runner's own /etc/speech-dispatcher must not affect the results.
export SPEECHD_SYSTEM_CONF="$tmp/system-speechd.conf"
run() { env -u XDG_CONFIG_HOME -u XDG_DATA_HOME HOME="$tmp/home" bash ./install-speechd-user.sh "$@"; }
home="$tmp/home"
mods="$home/.local/libexec/speech-dispatcher-modules"
mkdir -p "$home"

run --deb-dir "$tmp/debs" > "$tmp/out"
check '[ -x "$mods/sd_dengjen" ]' "installs the module where Speech Dispatcher looks for user modules"
check '[ -d "$home/.local/share" ]' "creates the data directory Speech Dispatcher resolves the module directory through"
check '[ -f "$mods/espeak-ng-data/phontab" ]' "installs the module's espeak-ng-data beside it"
check '[ -f "$home/.config/speech-dispatcher/modules/dengjen.conf" ]' "installs the module configuration"
check '[ "$(readlink "$home/.local/bin/dengjen")" = "$home/.local/lib/dengjen/dengjen" ]' "links the voice manager into ~/.local/bin"
check '[ -f "$home/.local/lib/dengjen/espeak-ng-data/phontab" ]' "installs the voice manager's espeak-ng-data beside it"
check 'grep -qx "voices install ku_TR-berfin_renas-medium" "$home/cli.calls"' "installs the Kurmanji voice by default"
check 'grep -q "pkill -f speech-dispatcher" "$tmp/out"' "says how to restart Speech Dispatcher"

: > "$mods/espeak-ng-data/stale"
rm "$home/cli.calls"
run --deb-dir "$tmp/debs" --no-voice > "$tmp/out"
check '[ ! -e "$mods/espeak-ng-data/stale" ]' "replaces the data of an earlier install"
check '[ ! -e "$home/cli.calls" ]' "skips the voice with --no-voice"

run --deb-dir "$tmp/debs" --voice en_GB-alba-low > /dev/null
check 'grep -qx "voices install en_GB-alba-low" "$home/cli.calls"' "installs the voice named by --voice"

printf 'AddModule "espeak-ng" "sd_espeak-ng" "espeak-ng.conf"\n' > "$SPEECHD_SYSTEM_CONF"
run --deb-dir "$tmp/debs" --no-voice > "$tmp/out"
check 'grep -q "$SPEECHD_SYSTEM_CONF" "$tmp/out"' "warns about the system speechd.conf when the user has none"
: > "$SPEECHD_SYSTEM_CONF"
printf 'AddModule "espeak-ng" "sd_espeak-ng" "espeak-ng.conf"\n' > "$home/.config/speech-dispatcher/speechd.conf"
run --deb-dir "$tmp/debs" --no-voice > "$tmp/out"
check 'grep -q "AddModule \"dengjen\"" "$tmp/out"' "warns when speechd.conf turns module detection off"
printf 'AddModule "dengjen" "sd_dengjen" "dengjen.conf"\n' >> "$home/.config/speech-dispatcher/speechd.conf"
run --deb-dir "$tmp/debs" --no-voice > "$tmp/out"
check '! grep -q "turns module detection off" "$tmp/out"' "does not warn once dengjen is listed"

mkdir -p "$home/.local/share/dengjen/voices/piper/x"
run --uninstall > /dev/null
check '[ ! -e "$mods/sd_dengjen" ] && [ ! -e "$mods/espeak-ng-data" ]' "uninstall removes the module"
check '[ ! -e "$home/.local/bin/dengjen" ] && [ ! -e "$home/.local/lib/dengjen" ]' "uninstall removes the voice manager"
check '[ ! -e "$home/.config/speech-dispatcher/modules/dengjen.conf" ]' "uninstall removes the configuration"
check '[ -d "$home/.local/share/dengjen/voices/piper/x" ]' "uninstall keeps downloaded voices"

# Speech Dispatcher derives the user module directory from XDG_DATA_HOME.
HOME="$tmp/home2" XDG_DATA_HOME="$tmp/home2/data" XDG_CONFIG_HOME="$tmp/home2/config" \
  bash ./install-speechd-user.sh --deb-dir "$tmp/debs" --no-voice > /dev/null
check '[ -x "$tmp/home2/libexec/speech-dispatcher-modules/sd_dengjen" ]' "follows XDG_DATA_HOME like Speech Dispatcher"
check '[ -f "$tmp/home2/config/speech-dispatcher/modules/dengjen.conf" ]' "follows XDG_CONFIG_HOME"

mkdir -p "$tmp/empty"
if run --deb-dir "$tmp/empty" > /dev/null 2> "$tmp/err"; then
  echo "FAIL: succeeds without the .deb files" >&2; fail=1
else
  check 'grep -q "needs dengjen-speechd_" "$tmp/err"' "names the missing .deb files"
fi

# Downloads go through a stand-in curl that serves a fake release directory.
mkdir -p "$tmp/bin" "$tmp/release"
cat > "$tmp/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_CURL_LOG"
out=""; url=""
while [ $# -gt 0 ]; do
  case "$1" in -o) out="$2"; shift ;; -*) ;; *) url="$1" ;; esac
  shift
done
src="$STUB_RELEASE/$(basename "$url")"
[ -f "$src" ] || exit 22
cp "$src" "$out"
STUB
chmod 755 "$tmp/bin/curl"
export STUB_RELEASE="$tmp/release" STUB_CURL_LOG="$tmp/curl.log"
download() { PATH="$tmp/bin:$PATH" run --version 9.9.9 --no-voice; }
stage_release() {
  rm -f "$tmp"/release/*
  cp "$tmp"/debs/*.deb "$tmp/release/"
  (cd "$tmp/release" && sha256sum ./*.deb | sed 's| \./| |' > "SHA256SUMS-deb-$arch.txt")
}

stage_release
download > "$tmp/out"
check '[ -x "$mods/sd_dengjen" ]' "installs from a download whose checksums match"
check 'grep -q -e "--proto =https" "$tmp/curl.log"' "downloads over https only"
run --uninstall > /dev/null

stage_release
printf 'tampered' >> "$tmp/release/dengjen-speechd_9.9.9-1_$arch.deb"
if download > /dev/null 2> "$tmp/err"; then
  echo "FAIL: installs a .deb whose checksum does not match" >&2; fail=1
else
  check 'grep -q "checksum mismatch" "$tmp/err"' "names the .deb whose checksum does not match"
  check '[ ! -e "$mods/sd_dengjen" ]' "installs nothing after a checksum mismatch"
fi

stage_release
rm "$tmp/release/SHA256SUMS-deb-$arch.txt"
if download > /dev/null 2> "$tmp/err"; then
  echo "FAIL: installs without a checksum file" >&2; fail=1
else
  check 'grep -q "checksum" "$tmp/err"' "says the release has no checksum file"
fi

stage_release
grep -v "dengjen-speechd_" "$tmp/release/SHA256SUMS-deb-$arch.txt" > "$tmp/sums" || true
cp "$tmp/sums" "$tmp/release/SHA256SUMS-deb-$arch.txt"
if download > /dev/null 2> "$tmp/err"; then
  echo "FAIL: installs a .deb the checksum file does not list" >&2; fail=1
else
  check 'grep -q "no checksum for dengjen-speechd_" "$tmp/err"' "names the .deb the checksum file omits"
fi

# wget has no switch that makes it refuse a plain-http redirect outside recursive mode.
cat > "$tmp/bin/wget" <<'STUB'
#!/usr/bin/env bash
out=""
while [ $# -gt 0 ]; do
  case "$1" in -O) out="$2"; shift ;; esac
  shift
done
[ -z "${STUB_WGET_FAIL:-}" ] || exit 4
printf '%s\n' "$STUB_WGET_HEADER" >&2
echo payload > "$out"
STUB
chmod 755 "$tmp/bin/wget"
wget_out="$tmp/wget.out"
wget_err="$tmp/wget.err"
stub_path="$tmp/bin:$PATH"
# Runs fetch_wget in a fresh shell; prints "returned N" on stderr when it comes back with a failure.
wget_fetch() {
  rm -f "$wget_out"
  env DENGJEN_INSTALL_SOURCE_ONLY=1 STUB_WGET_HEADER="$1" STUB_WGET_FAIL="${3:-}" PATH="$stub_path" \
    bash -c 'source ./install-speechd-user.sh; fetch_wget "$1" "$2" && exit 0; rc=$?; echo "returned $rc" >&2; exit "$rc"' \
    _ "${2:-https://example.com/x}" "$wget_out"
}
check 'wget_fetch "  Location: https://objects.example.com/x" > /dev/null 2>&1' "wget follows a redirect to https"
check 'wget_fetch "  Location: /releases/x" > /dev/null 2>&1' "wget follows a relative redirect"
check 'wget_fetch "  HTTP/1.1 200 OK" > /dev/null 2>&1' "wget accepts a response with no redirect"
for header in "  Location: http://evil.example.com/x" $'  Location:\thttp://evil.example.com/x' \
  "  LOCATION: HTTP://evil.example.com/x" "  Location: ftp://evil.example.com/x"; do
  if wget_fetch "$header" > /dev/null 2> "$wget_err"; then
    echo "FAIL: wget accepts the redirect header: $header" >&2; fail=1
  else
    check 'grep -q "refusing a redirect" "$wget_err"' "wget names a redirect it refuses"
    check '[ ! -e "$wget_out" ]' "wget leaves no file after a refused redirect"
  fi
done
if wget_fetch "  Location: https://objects.example.com/x" http://example.com/x > /dev/null 2> "$wget_err"; then
  echo "FAIL: wget accepts a plain-http URL" >&2; fail=1
fi
wget_fetch "" https://example.com/x 1 > /dev/null 2> "$wget_err" || true
check 'grep -q "^returned 1" "$wget_err"' "a failed wget download returns to the caller instead of exiting"

exit "$fail"
