# dengjen (Go bindings)

Go bindings for [`libdengjen`](../../crates/frontends/capi), the C API for
[dengjen-tts](../../README.md).

## Prerequisites

- Go 1.27+
- A Rust toolchain (to build `libdengjen` from source — see the parent
  repository's own build prerequisites)
- A C compiler (for cgo)
- eSpeak-ng data for synthesis tests: either install `espeak-ng`, or point
  `DENGJEN_ESPEAKNG_DATA_DIRECTORY` at a directory that holds
  `espeak-ng-data`

## Building and testing

```bash
make test        # builds libdengjen in release mode, then runs `go test` on the dengjen package
make test-race   # the same under the race detector
make test-asan   # the same under AddressSanitizer
make test-stt    # builds libdengjen-stt, then tests the stt package
```

`make native` alone builds just the native library, without running tests.
The close-race tests use the synthetic voice fixture by default. Set
`LIBDENGJEN_TEST_PIPER_STD` and `LIBDENGJEN_TEST_PIPER_RT` to the config files
of a standard and a realtime Piper voice to run them on real voices; without
`LIBDENGJEN_TEST_PIPER_RT` the realtime case skips.

## Usage

```go
import dengjen "github.com/ZirekHQ/dengjen/bindings/go"

voice, err := dengjen.LoadVoice("/path/to/voice/config.json")
if err != nil {
    log.Fatal(err)
}
defer voice.Close()

params := dengjen.SynthesisParams{Mode: dengjen.SynthModeLazy, Rate: 10, Volume: 100, Pitch: 50}
_, err = voice.SpeakToFile("Hello, world.", params, "out.wav")
```

For streaming synthesis (audio delivered incrementally via a callback):

```go
err = voice.Speak("Hello, world.", params, func(e dengjen.SynthesisEvent) bool {
    switch e.Type {
    case dengjen.EventSpeech:
        // e.Data is a chunk of raw PCM audio
    case dengjen.EventFinished:
        // stream complete
    case dengjen.EventError:
        // e.Err describes what went wrong
    }
    return true // keep receiving events; return false to stop early
})
```

## Closing a voice

A `Voice` is safe for concurrent use, and `Close` may run while other calls on
the same voice are in progress:

- `Close` stops the voice's `Speak` requests at their next audio chunk, then
  waits for calls still running on the voice, blocking `Speak` and
  `SpeakToFile` included. A call that starts after `Close` returns
  `ErrVoiceClosed`.
- A running `SpeakToFile` is not stopped: `Close` waits until it has written
  the whole file.
- `Close` called from the voice's own `Speak` callback returns without
  waiting for that `Speak`. That `Speak` delivers no further `FINISHED` or
  `ERROR` event, so do not wait for one. This holds only for the `Close` that
  unloads the voice. A callback's `Close` that follows another goroutine's
  `Close` does nothing, and that `Speak` still ends with `FINISHED` or `ERROR`.
- `Close` called from a callback also returns without waiting when waiting
  would close a cycle of `Close` calls (A's callback closes B while B's
  closes A, or any longer chain).
- The `Close` that unloads the voice deadlocks if a running callback of the
  voice waits for the goroutine that calls it, for example through a channel
  that goroutine has to read.
- A second `Close` does nothing and does not wait, even while the first is
  still waiting. A voice that is never closed is unloaded by the garbage
  collector.

## Callback safety

`onEvent` (passed to `Speak`) must not call `runtime.Goexit` (which
`testing.T.Fatal` does internally): it would unwind across the C/Rust call
frames that invoke it, which is undefined behavior at this FFI boundary. A
panic in `onEvent` is recovered and stops synthesis, as if `onEvent` had
returned false.

## Known limitations

- This is the **development copy** of the Go bindings. Its cgo build flags
  (`dengjen.go`) resolve `libdengjen.h` and the built native library via
  paths relative to this directory (`../../crates/frontends/capi`,
  `../../target/release`), so it is not `go get`-able as a
  standalone dependency from here.
- For a standalone, `go get`-able module with prebuilt binaries for
  linux/amd64, linux/arm64, windows/amd64, and darwin/arm64, use
  [github.com/ZirekHQ/dengjen-tts-go](https://github.com/ZirekHQ/dengjen-tts-go)
  instead — it's generated from the bindings on every tagged release.
- A consumer binary built against *this* development copy needs
  `LD_LIBRARY_PATH` (or an equivalent runtime library search path)
  pointing at the directory holding the built `libdengjen` shared
  library at *run time*, not just at build/test time — the Makefile's
  library path only covers the test binary.
  (`dengjen-tts-go` doesn't have this limitation on Linux and macOS — it
  bakes an rpath in. Windows has no rpath equivalent; its consumers still
  need `libdengjen.dll` next to their built executable, or its directory
  on `PATH`. `dengjen-tts-go`'s Windows DLL also needs the
  [Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist)
  on the target machine, since it's built with MSVC's default dynamic C
  runtime.)
- This is a thin wrapper: `Speak`'s callback shape mirrors the C API
  closely rather than offering a fully idiomatic Go redesign (channels,
  `context.Context`-driven cancellation).

## Speech recognition

The `stt` package wraps `libdengjen-stt`. It is a separate package so text-to-speech users never
link sherpa-onnx; the published module ships its libraries for linux/amd64, windows/amd64 and
darwin/arm64 (not linux/arm64).

```go
r, err := stt.Load(modelDir, modelSHA256, 2)
if err != nil {
	return err
}
defer r.Close()
text, err := r.Recognize(samples, 16000) // mono float32 in [-1, 1]
if errors.Is(err, stt.ErrInvalidAudio) {
	// empty buffer or a zero sample rate
}
```

A `Recognizer` runs one call at a time; `Close` waits for a running `Recognize`, and a call after
`Close` returns `stt.ErrClosed`.

On Windows, put `stt/lib/windows_amd64` on `PATH` next to your executable's DLLs.
