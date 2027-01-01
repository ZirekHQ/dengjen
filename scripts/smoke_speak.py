"""Synthesizes one sentence through a running dengjen-tts-grpc server.

smoke_speak.py <port> <voice-config-path>
Exits non-zero when the audio is empty or silent.
"""

import sys
from pathlib import Path

import grpc

PROTO_DIR = Path(__file__).resolve().parent.parent / "crates/frontends/grpc/proto"

port, voice = sys.argv[1:]
sys.path.insert(0, str(PROTO_DIR))
messages, services = grpc.protos_and_services("dengjen_grpc.proto")

with grpc.insecure_channel(f"127.0.0.1:{port}") as channel:
    server = services.DengjenGrpcStub(channel)
    location = messages.VoiceConfigLocation(path=str(Path(voice).resolve()))
    loaded = server.LoadVoice(location, timeout=120)
    request = messages.SynthesisRequest(
        voice_key=loaded.voice_key, text="Release smoke test."
    )
    chunks = server.SynthesizeUtterance(request, timeout=120)
    audio = b"".join(chunk.audio_bytes for chunk in chunks)

if not any(audio):
    sys.exit(f"::error::the packaged server returned no sound ({len(audio)} bytes)")
print(f"synthesized {len(audio)} bytes of audio")
