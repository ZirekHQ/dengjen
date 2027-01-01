#!/usr/bin/env bash
# Usage: DENGJEN_EXAMPLE_VOICE=/path/voice.onnx.json call_sequence.sh [output.pcm]
# Writes raw 16-bit little-endian PCM (no WAV header) to the output file. The sample rate is not written; read audio.sampleRate from the LoadVoice reply.
# Needs grpcurl and jq on PATH and a running dengjen-tts-grpc. Optional: DENGJEN_GRPC_ADDRESS (default 127.0.0.1:49314), DENGJEN_PROTO_DIR (directory holding dengjen_grpc.proto, default .), DENGJEN_GRPC_AUTH_TOKEN (the server's token, sent as a bearer header), DENGJEN_GRPC_TLS_CERT (the server's certificate; required with a token).
set -euo pipefail

ADDRESS="${DENGJEN_GRPC_ADDRESS:-127.0.0.1:49314}"
PROTO_DIR="${DENGJEN_PROTO_DIR:-.}"
VOICE="${DENGJEN_EXAMPLE_VOICE:?set DENGJEN_EXAMPLE_VOICE to a voice manifest (.onnx.json)}"
OUT="${1:-output.pcm}"
# The server trims the token; tr reads it from stdin, so it stays out of the process list.
DENGJEN_GRPC_AUTH_TOKEN="$(printf '%s' "${DENGJEN_GRPC_AUTH_TOKEN:-}" | tr -d '[:space:]')"
export DENGJEN_GRPC_AUTH_TOKEN

TRANSPORT=(-plaintext)
if [[ -n "${DENGJEN_GRPC_TLS_CERT:-}" ]]; then
    TRANSPORT=(-cacert "$DENGJEN_GRPC_TLS_CERT")
elif [[ -n "$DENGJEN_GRPC_AUTH_TOKEN" ]]; then
    echo "error: set DENGJEN_GRPC_TLS_CERT; the token is not sent without TLS" >&2
    exit 1
fi

call() {
    local method="$1"
    shift
    if [[ -n "$DENGJEN_GRPC_AUTH_TOKEN" ]]; then
        # grpcurl expands the variable itself, so the token stays out of the process list.
        set -- -expand-headers -H 'authorization: Bearer ${DENGJEN_GRPC_AUTH_TOKEN}' "$@"
    fi
    grpcurl "${TRANSPORT[@]}" -import-path "$PROTO_DIR" -proto dengjen_grpc.proto "$@" "$ADDRESS" "$method"
}

# tag::version[]
call dengjen_grpc.DengjenGrpc/GetDengjenVersion -d '{}'
# end::version[]

# tag::load[]
voice_key=$(jq -n --arg path "$VOICE" '{path: $path}' \
    | call dengjen_grpc.DengjenGrpc/LoadVoice -d @ | jq -r '.voiceKey')
# end::load[]
echo "voice_key=$voice_key"

# tag::synthesize[]
jq -n --arg key "$voice_key" --arg text "Hello from the gRPC server." \
    '{voice_key: $key, text: $text, synthesis_mode: "MODE_LAZY"}' \
    | call dengjen_grpc.DengjenGrpc/SynthesizeUtterance -d @ \
    | jq -r '.audioBytes // empty' | while read -r chunk; do printf '%s' "$chunk" | base64 --decode; done > "$OUT"
# end::synthesize[]
echo "wrote $OUT ($(wc -c < "$OUT") bytes)"
