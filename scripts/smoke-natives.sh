#!/usr/bin/env bash
# Loads the packaged libraries from a clean directory and starts the packaged server.
#   smoke-natives.sh <native-dir> [--baseline-cpu] [--speak] [--recognize]
# --baseline-cpu also starts the server on an emulated x86_64 CPU without AVX (needs qemu-user).
# --speak synthesizes a sentence on every started server. It needs grpcio-tools, DENGJEN_SMOKE_VOICE
# (a voice .onnx.json) and DENGJEN_ESPEAKNG_DATA_DIRECTORY (the parent of espeak-ng-data).
set -euo pipefail
python="$(command -v python3 || command -v python)"
here="$(cd "$(dirname "$0")" && pwd)"
dir="$(cd "${1:?native-dir}" && pwd)"; shift
baseline_cpu=false; speak=false; recognize=false
for option in "$@"; do
  case "$option" in
    --baseline-cpu) baseline_cpu=true ;;
    --speak) speak=true ;;
    --recognize) recognize=true ;;
    *) echo "smoke-natives: unknown option '$option'" >&2; exit 2 ;;
  esac
done
case "$(uname -s)" in
  Linux) lib="$(ls "$dir"/lib*dengjen_stt.so)" ;;
  Darwin) lib="$(ls "$dir"/lib*dengjen_stt.dylib)" ;;
  *) lib="$(ls "$dir"/*dengjen_stt.dll)" ;;
esac

env -i PATH="$PATH" "$python" -I - "$dir" "$lib" <<'PY'
import ctypes, os, sys
directory, lib = sys.argv[1], sys.argv[2]
if hasattr(os, "add_dll_directory"):
    os.add_dll_directory(directory)
stt = ctypes.CDLL(lib)
stt.libdengjenSttAbiVersion.restype = ctypes.c_uint32
assert stt.libdengjenSttAbiVersion() == 1, "ABI version mismatch"
print("libdengjen-stt loaded from", directory)
PY

server="$dir/dengjen-tts-grpc"
if [ -e "$server.exe" ]; then server="$server.exe"; fi
log="$(mktemp)"; pid=""; port=""
server_env=(PATH="$PATH" DENGJEN_GRPC_SERVER_PORT=0 DENGJEN_GRPC_ALLOW_UNAUTHENTICATED=1)
if [ "$speak" = true ]; then
  voice_dir="$(cd "$(dirname "${DENGJEN_SMOKE_VOICE:?}")" && pwd)"
  server_env+=(DENGJEN_GRPC_VOICE_ROOTS="$voice_dir")
  server_env+=(DENGJEN_ESPEAKNG_DATA_DIRECTORY="${DENGJEN_ESPEAKNG_DATA_DIRECTORY:?}")
fi
stop_server() {
  if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; pid=""; fi
}
trap 'stop_server; rm -f "$log"' EXIT

fail() { cat "$log" >&2; echo "::error::$1" >&2; exit 1; }

announced_port() { sed -n 's/^DENGJEN_GRPC_LISTENING port=\([0-9][0-9]*\).*/\1/p' "$log"; }

# Starts the server through the given command prefix and sets port to the one the server announces.
start_server() {
  : > "$log"; port=""
  env -i "${server_env[@]}" "$@" "$server" > "$log" 2>&1 &
  pid=$!
  for _ in $(seq 1 30); do
    port="$(announced_port)"
    if [ -n "$port" ]; then return; fi
    kill -0 "$pid" 2>/dev/null || fail "packaged server exited during startup"
    sleep 1
  done
  fail "packaged server never announced its port"
}

# A server can exit after it announces its port, so check it again after a short wait.
check_server() {
  start_server "$@"
  if [ "$speak" = true ]; then
    "$python" -I "$here/smoke_speak.py" "$port" "$DENGJEN_SMOKE_VOICE" || fail "packaged server did not speak"
  fi
  sleep 2
  kill -0 "$pid" 2>/dev/null || fail "packaged server exited after it announced its port"
}

if [ "$baseline_cpu" = true ]; then
  check_server qemu-x86_64 -cpu Nehalem
  stop_server
  echo "server works on a CPU without AVX"
fi
check_server
echo "server works"

if [ "$recognize" = true ]; then
  : "${DENGJEN_STT_MODEL_DIR:?}" "${DENGJEN_STT_MODEL_SHA256:?}"
  "$python" -I "$here/smoke_recognize.py" "$dir" "$lib"
fi
