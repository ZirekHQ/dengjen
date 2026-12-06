# libdengjen

C API bindings for the dengjen-tts speech synthesis engine.

Exposes `extern "C"` functions such as `libdengjenLoadVoiceFromConfigPath`, `libdengjenSpeak`, and `libdengjenSpeakToFile`, delivering audio and completion events to a caller-supplied `SpeechSynthesisCallback` via a `SynthesisEvent` struct; the C header is generated from this crate with `cbindgen`.

## ABI stability

- `libdengjenAbiVersion()` returns the ABI version, equal to `DENGJEN_ABI_VERSION` in the header. An incompatible change to an exported function or struct bumps it. It is informational: the library never checks it against the caller. The Go `init` and the Java `DengjenLib` static initializer compare it with the version they were built for before any other call.
- `libdengjenSpeak` and `libdengjenSpeakToFile` take `const SynthesisParams *`. Set `struct_size` to `sizeof(SynthesisParams)` as you compiled it. Later versions only append fields and read them when `struct_size` covers them, so a caller built against an older header keeps working.
- A `struct_size` smaller than the first layout is reported as `INVALID_CONFIGURATION` in `out_error`.
- A string argument that is not valid UTF-8 is reported as `INVALID_UTF8_SEQUENCE` in `out_error`.

## Unloading a voice

`libdengjenUnloadDengjenVoice` stops running nonblocking synthesis and waits for its workers. While waiting, it runs the voice's unstarted requests on a temporary thread, so a callback can unload another voice while every worker is busy. If that thread cannot be started, such an unload can still deadlock. When callbacks unload voices in a cycle (A's unloads B while B's unloads A, or any longer chain), the unload that would close it logs a warning and does not wait, so keep the `user_data` of each nonblocking synthesis on that voice alive until its last event. It does not wait for blocking calls (`libdengjenSpeak` with `nonblocking == 0`, and `libdengjenSpeakToFile`): do not unload a voice while one runs on it, including from its own callback.

## Logging

The library writes no log output unless you register a callback:

```c
typedef void (*DengjenLogCallback)(int32_t level, const char *target,
                                   const char *message, void *user_data);

void libdengjenSetLogCallback(DengjenLogCallback callback, void *user_data,
                              int32_t max_level, struct ExternError *out_error);
```

Levels run from `DENGJEN_LOG_ERROR` (1) through `DENGJEN_LOG_WARN`, `DENGJEN_LOG_INFO` and `DENGJEN_LOG_DEBUG` to `DENGJEN_LOG_TRACE` (5). The callback receives `tracing` events at `max_level` or more severe. Records that dependencies write through the `log` crate do not reach it, including the record of a panic caught at the C API boundary: read that failure from `out_error`. With or without a callback, Rust still prints a panic to stderr. `target` names the source of the event; `message` is its text and fields, followed by the spans enclosing it.

Registration succeeds once per process: you cannot change or remove the callback or `max_level`. It fails with `NULL_POINTER` for a null `callback`, `INVALID_CONFIGURATION` for an unknown `max_level`, and `OPERATION_ERROR` if a callback or another Rust `tracing` subscriber is already installed. A failed call does not use up the registration.

Rules for the callback:

- The library calls it from any of its threads, possibly concurrently.
- `target` and `message` are valid only until it returns.
- `callback` and `user_data` must stay valid until the process exits.
- It must not unwind or throw into the library.
- It must not call libdengjen, or wait for a thread that does.
- Events raised on its own thread while it runs are dropped.
- One failure can produce several error events.
- Messages can contain file paths.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
