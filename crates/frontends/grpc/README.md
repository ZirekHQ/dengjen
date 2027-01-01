# dengjen-tts-grpc

gRPC server frontend for the dengjen-tts speech synthesis engine.

Serves the `DengjenGrpc` service defined in `proto/dengjen_grpc.proto` over `tonic`, loading voices from a config path and streaming synthesized audio back to clients.

## Authentication

The server listens on `127.0.0.1` only, but any local process can reach that port, so it requires `authorization: Bearer <token>` metadata on every call, where the token is the value of `DENGJEN_GRPC_AUTH_TOKEN`. A missing or wrong token returns `UNAUTHENTICATED` with one fixed message. The token must have at least 32 characters; a shorter one is a startup error. A client that spawns the server should generate a random token per launch, pass it in the server's environment and send it on every call. The check does not cover the `DENGJEN_GRPC_LISTENING` announcement line on stdout, which carries only the port.

With `DENGJEN_GRPC_AUTH_TOKEN` unset or blank the server refuses to start. Set `DENGJEN_GRPC_ALLOW_UNAUTHENTICATED=1` to run it without authentication; it then logs a warning at startup. Any other non-blank value of that variable is a startup error, and a set token always wins over it.

## TLS

The token travels only over TLS. `DENGJEN_GRPC_TLS_CERT` and `DENGJEN_GRPC_TLS_KEY` name the server's certificate and private key, as PEM files. With both set, the server accepts TLS connections only. The client trusts that certificate, so give a self-signed one the names `localhost` and `127.0.0.1`. [The gRPC page](https://zirekhq.github.io/dengjen/next/start-grpc.html) shows how to create the pair.

The server stops at startup when:

- A token is set without the pair and without `DENGJEN_GRPC_TLS_EPHEMERAL=1`.
- Only one of the two variables is set.
- A file is unreadable or is not valid PEM, or the key does not match the certificate.
- On Unix, the group or others can read the key file.

With no token (`DENGJEN_GRPC_ALLOW_UNAUTHENTICATED=1`) and no TLS variable, the server serves plaintext.

The server closes a connection that does not finish the TLS handshake within 10 seconds.

With or without TLS, the server also closes a connection that sends no accepted request within 30 seconds. A request with a missing or wrong token is not accepted, and a ping is not a request. At most 64 connections can wait for their first accepted request; a new one above that number closes the oldest. After its first accepted request, a connection can stay idle. Without a token, the server accepts requests from every local program, so set a token to stop other programs from holding a connection open for more than 30 seconds. A local program that opens many connections can still push out a new client that has not sent its first accepted request.

A program that starts the server itself can set `DENGJEN_GRPC_TLS_EPHEMERAL=1` in place of the two files. The server then creates a self-signed certificate for `localhost` and `127.0.0.1` and keeps the private key in memory. Before the `DENGJEN_GRPC_LISTENING port=<port>` line, it prints `DENGJEN_GRPC_TLS_CERT_DER=<base64>` on stdout. The client trusts that certificate for this run only. The server accepts TLS connections only. It stops at startup when the value is not `1`, or when either file variable is also set.

## Startup

The server stops at startup with an error when:

- ONNX Runtime cannot initialize.
- `DENGJEN_GRPC_SERVER_PORT` is not a port number from 0 to 65535. Unset or blank means `49314`, and `0` lets the OS pick a free port.
- A variable described in the sections below has an unusable value.

## Limits

The server caps its resource use. Each cap reads an environment variable. An unset or blank value keeps the default. Zero, a value that is not a positive whole number, or a concurrency cap above tokio's `Semaphore::MAX_PERMITS` stops the server at startup.

| Variable | Default | Effect when exceeded |
| --- | --- | --- |
| `DENGJEN_GRPC_MAX_VOICES` | `16` | `LoadVoice` of a new voice returns `RESOURCE_EXHAUSTED`. |
| `DENGJEN_GRPC_MAX_TEXT_BYTES` | `65536` | Synthesis requests with longer text return `INVALID_ARGUMENT`. |
| `DENGJEN_GRPC_MAX_CONCURRENT_SYNTHESIS` | `4` | Synthesis and voice loads beyond the cap return `RESOURCE_EXHAUSTED`. |
| `DENGJEN_GRPC_MAX_CONCURRENT_RECOGNITION` | `1` | `Recognize` calls beyond the cap return `RESOURCE_EXHAUSTED`. |
| `DENGJEN_GRPC_MAX_MESSAGE_BYTES` | `16777216` | Maximum gRPC message size, applied to requests and responses. |
| `DENGJEN_GRPC_MAX_CONCURRENT_INSTALLS` | `1` | `InstallVoice` calls beyond the cap return `RESOURCE_EXHAUSTED`. |
| `DENGJEN_GRPC_MAX_VOICE_BYTES` | `1073741824` | `InstallVoice` of a voice whose catalogue entry declares more bytes returns `RESOURCE_EXHAUSTED` before any download. |

`LoadVoice` logs the underlying filesystem or parse error server-side. A config that is missing, outside the allowed directories, not a regular file, over 1 MiB, invalid or fails to load gets the same `NOT_FOUND` answer, `The voice could not be loaded`, so the error text says nothing about the file. While every synthesis slot is busy, a call for an uncached config that passes the path checks returns `RESOURCE_EXHAUSTED` and one for a missing file returns `NOT_FOUND`, so a caller can still tell them apart under load.

| Variable | Effect |
| --- | --- |
| `DENGJEN_GRPC_VOICE_ROOTS` | Directories `LoadVoice` may read configs from, separated like `PATH` (`:` on Unix, `;` on Windows). A config outside them, or a symlink or `..` path that resolves outside them, is refused. On Windows, a device path, or a network path (`\\server\share`) on a share that holds none of them, is refused without contacting the server; a mapped drive or a local link to a share is resolved first. Name the server and share as in this list: an alias or IP address of the same server is refused. A path that contains a reserved device name, such as `NUL`, is refused too. Unset or blank allows only the voices directory: `DENGJEN_GRPC_VOICES_DIR` (unless `DENGJEN_GRPC_VOICES_MODEL_TYPE` is `stt`), else `DENGJEN_VOICES_DIR`, else `dengjen/voices` under the platform data directory. Setting this variable replaces that default; list the voices directory too to keep it. An entry that is not an existing directory stops the server at startup. |

## Synthesis from phonemes

`SynthesizeUtterance` and `SynthesizeUtteranceRealtime` take `phonemes` in place of `text`. The server then runs no text phonemizer. `phonemes` holds the phoneme symbols of one utterance in the sound set of the voice, with spaces between words. A MeloTTS voice also reads one `phones:tone` group per line.

- `VoiceDescriptor.sound_set` lists the symbols that the voice accepts, sorted; an OpenJTalk voice lists single characters. It leaves out padding symbols, boundary symbols and MeloTTS tones. A space is always accepted between phonemes, listed or not.
- Set exactly one of a non-empty `text` and a non-blank `phonemes`.
- `synthesis_mode` and `batch_size` have no effect; the request is one utterance.
- The `DENGJEN_GRPC_MAX_TEXT_BYTES` limit applies to `phonemes` too.
- A character that is no part of a symbol of the voice, or a MeloTTS tone that the voice does not have, fails with `INVALID_ARGUMENT`, and the message names it. A space between phonemes is always accepted.
- A padding or boundary symbol fails in the same way. An OpenJTalk voice is the exception: it reads them as markers.
- On a MeloTTS voice, a `:` needs a phone before it and a tone after it.
- A tab does not separate words. An OpenJTalk voice refuses a tab, and so does every voice that has no tab symbol.

## Speech recognition

`Recognize` takes mono 16-bit little-endian PCM (`pcm_s16le`) and its `sample_rate` and returns the transcript. It exists only in builds with the `stt` cargo feature; other builds answer `UNIMPLEMENTED`.

| Variable | Effect |
| --- | --- |
| `DENGJEN_GRPC_STT_MODEL_DIR` | Directory holding `model.int8.onnx` and `tokens.txt`. |
| `DENGJEN_GRPC_STT_MODEL_SHA256` | Expected SHA-256 of `model.int8.onnx`. |
| `DENGJEN_GRPC_STT_TOKENS_SHA256` | Expected SHA-256 of `tokens.txt`. |

Set all three or none. A setup that sets only the first two fails at startup until it adds the tokens checksum. The server verifies both checksums and loads the model at startup and exits on failure. With neither set, `Recognize` returns `FAILED_PRECONDITION`. Empty audio, audio shorter than 25 ms, an odd byte count or a sample rate that is zero or above `i32::MAX` returns `INVALID_ARGUMENT`. A failed decode returns `INTERNAL`.

## Voice manager

`FetchCatalogue`, `ListVoices`, `ListInstalledVoices`, `InstallVoice` and `RemoveVoice` download, verify, install and remove voices, so a client needs no downloader of its own.

| Variable | Effect |
| --- | --- |
| `DENGJEN_GRPC_VOICES_DIR` | Directory voices install into, as `<model type>/<key>/`. Files keep their catalogue names, so a Piper voice's config is `<key>.onnx.json`, ready for `LoadVoice`. |
| `DENGJEN_GRPC_VOICES_CATALOGUE_URL` | URL of the catalogue JSON, in the `piper-voices` `voices.json` format with a `sha256_digest` for every file. See [the voice manager](https://zirekhq.github.io/dengjen/next/voice-manager.html) for the official list. |
| `DENGJEN_GRPC_VOICES_FILES_BASE_URL` | Base URL that the catalogue's file paths resolve against. |
| `DENGJEN_GRPC_VOICES_MODEL_TYPE` | Install subdirectory; defaults to `piper`. `stt` manages the built-in speech recognition models. |

With `stt`, only `DENGJEN_GRPC_VOICES_DIR` is required: the catalogue is built in, `DENGJEN_GRPC_VOICES_CATALOGUE_URL` is unused, and `DENGJEN_GRPC_VOICES_FILES_BASE_URL` overrides the download location. One server manages one model type.

Otherwise, set the first three together or not at all. With none set, the voice manager RPCs return `FAILED_PRECONDITION`. `FetchCatalogue` downloads and caches the catalogue, and after a restart the cached copy serves `ListVoices` until the next fetch. When the official address serves a list with a lower version than the cached one, `FetchCatalogue` returns `FAILED_PRECONDITION` and the cached list stays. `ListInstalledVoices` returns the installed voices, and in `damaged` the keys of voices that have lost a file; `InstallVoice` repairs them. A voice installed before 4.0.0 records no file list, so only its `<key>.onnx` and `<key>.onnx.json` are checked. `InstallVoice` streams `InstallProgress`, checks every file's digest, and stops when the client drops the stream; the next call resumes the partial download. A second call on a voice that is being installed or removed returns `ABORTED`. Hosts other than loopback must use HTTPS. Errors name the voice key but never a server path or URL.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
