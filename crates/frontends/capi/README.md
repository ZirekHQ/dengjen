# libdengjen

C API bindings for the dengjen-tts speech synthesis engine.

Exposes `extern "C"` functions such as `libdengjenLoadVoiceFromConfigPath`, `libdengjenSpeak`, and `libdengjenSpeakToFile`, delivering audio and completion events to a caller-supplied `SpeechSynthesisCallback` via a `SynthesisEvent` struct; the C header is generated from this crate with `cbindgen`.

## ABI stability

- `libdengjenAbiVersion()` returns the ABI version, equal to `DENGJEN_ABI_VERSION` in the header. An incompatible change to an exported function or struct bumps it. It is informational: the library never checks it against the caller. The Go `init` and the Java `DengjenLib` static initializer compare it with the version they were built for before any other call.
- `libdengjenSpeak` and `libdengjenSpeakToFile` take `const SynthesisParams *`. Set `struct_size` to `sizeof(SynthesisParams)` as you compiled it. Later versions only append fields and read them when `struct_size` covers them, so a caller built against an older header keeps working.
- A `struct_size` smaller than the first layout is reported as `INVALID_CONFIGURATION` in `out_error`.
- A string argument that is not valid UTF-8 is reported as `INVALID_UTF8_SEQUENCE` in `out_error`.

## Events

`SynthesisEvent.data` is null when `len` is 0: in FINISHED and ERROR events, and in a SPEECH event with no samples. Pass every event, with or without bytes, to `libdengjenFreeSynthesisEvent`.

## Voice handles

A `DengjenVoice *` is an opaque token, not an address: never dereference it. A call with a handle that was unloaded, or that the library never returned, reports `ErrorCode_INVALID_HANDLE` (-1000) in `out_error`. The library never reuses a handle.

## Unloading a voice

`libdengjenUnloadDengjenVoice` removes the voice, stops its running synthesis and waits until no call on it runs on another thread. This includes blocking calls (`libdengjenSpeak` with `nonblocking == 0`, and `libdengjenSpeakToFile`). A running `libdengjenSpeakToFile` is not stopped: the unload waits for it to write its whole file. While waiting, it finishes the voice's unstarted requests on a temporary thread: each one synthesizes nothing and sends one FINISHED, or one ERROR if its synthesis mode is invalid. So a callback can unload another voice while every delivery thread is busy. If that thread cannot be started, such an unload can still deadlock.

It does not wait in two cases, and logs a warning in the second:

- The unload runs inside a call on the same voice, such as from that voice's callback. The voice stops delivering chunks, and its resources are freed when that call returns. That request sends no further event, not even FINISHED or ERROR: a failure after the unload is logged as a warning instead.
- Waiting would close a cycle of unloads between callbacks (A's unloads B while B's unloads A, or any longer chain). Keep the `user_data` of each nonblocking synthesis alive until its last event.

Unloading a handle that is not loaded, including a second unload of the same handle, does not wait, even while the first unload is still waiting. It logs a warning, except inside a call on that voice, where it stops that request's further events as described above. NULL does nothing. A panic inside the unload stops it and does not reach the caller; Rust prints the panic to stderr.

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
