# libdengjen

C API bindings for the dengjen-tts speech synthesis engine.

Exposes `extern "C"` functions such as `libdengjenLoadVoiceFromConfigPath`, `libdengjenSpeak`, and `libdengjenSpeakToFile`, delivering audio and completion events to a caller-supplied `SpeechSynthesisCallback` via a `SynthesisEvent` struct; the C header is generated from this crate with `cbindgen`.

## ABI stability

- `libdengjenAbiVersion()` returns the ABI version, equal to `DENGJEN_ABI_VERSION` in the header. An incompatible change to an exported function or struct bumps it. It is informational: the library never checks it against the caller. The Go `init` and the Java `DengjenLib` static initializer compare it with the version they were built for before any other call.
- `libdengjenSpeak` and `libdengjenSpeakToFile` take `const SynthesisParams *`. Set `struct_size` to `sizeof(SynthesisParams)` as you compiled it. Later versions only append fields and read them when `struct_size` covers them, so a caller built against an older header keeps working.
- A `struct_size` smaller than the first layout is reported as `INVALID_CONFIGURATION` in `out_error`.
- A string argument that is not valid UTF-8 is reported as `INVALID_UTF8_SEQUENCE` in `out_error`.

## Unloading a voice

`libdengjenUnloadDengjenVoice` stops running nonblocking synthesis and waits for its workers. While waiting, it runs the voice's unstarted requests on a temporary thread, so a callback can unload another voice while every worker is busy. If that thread cannot be started, such an unload can still deadlock. Callbacks must not unload voices in a cycle (A's unloads B while B's unloads A, or any longer chain), as each waits for the next to return. It does not wait for blocking calls (`libdengjenSpeak` with `nonblocking == 0`, and `libdengjenSpeakToFile`): do not unload a voice while one runs on it, including from its own callback.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
