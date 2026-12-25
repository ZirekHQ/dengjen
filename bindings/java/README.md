# dengjen (Java bindings)

Java bindings for [`libdengjen`](../../crates/frontends/capi), the C API for
[dengjen-tts](../../README.md), built on the Java FFM API
(`java.lang.foreign`).

## Prerequisites

- To build: JDK 25 (the Gradle toolchain pins it).
- To use: Java 22 or newer. The classes target Java 22, the first release where the FFM API is
  final.
- A Rust toolchain (to build `libdengjen` from source — see the parent
  repository's own build prerequisites)

## Building and testing

```bash
make test    # builds libdengjen (release), runs all test suites, repeats unit + integration on Java 22
```

`make native` alone builds just the native library, without running tests.

## Usage

```java
try (Voice voice = Voice.load("/path/to/voice/config.json")) {
    AudioInfo info = voice.getAudioInfo();

    SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
    voice.speakToFile("Hello, world.", params, "out.wav");
}
```

For streaming synthesis (audio delivered incrementally via a callback):

```java
try (Voice voice = Voice.load("/path/to/voice/config.json")) {
    SynthesisParams params = new SynthesisParams(SynthesisMode.LAZY, 10, 100, 50, 0);
    voice.speak("Hello, world.", params, event -> {
        switch (event.type()) {
            case SPEECH -> { /* event.data() is a chunk of raw PCM audio */ }
            case FINISHED -> { /* stream complete */ }
            case ERROR -> { /* event.error() describes what went wrong */ }
        }
        return true; // keep receiving events; return false to stop early
    });
}
```

## Speech recognition

`Recognizer` wraps `libdengjen-stt`. Add the natives for your platform next to the bindings:

```kotlin
runtimeOnly("io.github.zirekhq:dengjen-stt-natives:<version>:linux-x86_64")
```

```java
try (Recognizer recognizer = Recognizer.load(modelDir, modelSha256, 2)) {
  String text = recognizer.recognize(samples, 16_000);
}
```

The natives jar has no ONNX Runtime. The binding downloads the file it pins on the first use (the
same file text to speech downloads) and keeps it in the cache; offline hosts set
`-Ddengjen.stt.onnxruntime.path` (see [Choosing an ONNX Runtime](#choosing-an-onnx-runtime)).

`samples` are mono floats in [-1, 1]. Failures throw `SttException` with an `SttErrorCode`. Set
`-Ddengjen.stt.native.dir=<dir>` to load a directory you built yourself instead of the classpath
jar. On Windows, `onnxruntime.dll` must be the only ONNX Runtime loaded in the JVM, so combine
this with the text-to-speech bindings only when both use the same ONNX Runtime version.

## Choosing an ONNX Runtime

Text to speech and speech recognition each read their own settings, because sherpa-onnx needs the
ONNX Runtime build it was compiled against. Use the `dengjen.onnxruntime` prefix for text to
speech and `dengjen.stt.onnxruntime` for speech recognition:

| System property | Meaning |
|---|---|
| `<prefix>.path` | A library file already on disk, used as is. |
| `<prefix>.url` and `<prefix>.sha256` | Download this file once and use it only if its SHA-256 matches. A URL without a digest is refused. |
| `<prefix>.file` | Optional with `.url`: the file name to keep it under, when the URL does not end in one. |
| `dengjen.cache.dir` | Where downloads are kept (default `~/.cache/dengjen` on Linux, `~/Library/Caches/dengjen` on macOS, `%LOCALAPPDATA%\dengjen\cache` on Windows). |

Downloads land in `<cache>/onnxruntime/<sha256>/<file name>`. A partial or mismatched download is
never used, and a later run reuses the verified file without going online. Pointing at your own
build (a GPU one, or a newer patch release) is at your own risk: it has to be a version the native
library supports. For speech recognition the file is stored under the name sherpa-onnx links
against, and `-Ddengjen.stt.native.dir` ignores these settings because it names a complete
directory.

## Callback safety

The handler passed to `speak` should return promptly. The binding never lets a
handler's exception unwind across the native call frames that invoke it. It
catches the first one and stops the request instead.

- A blocking `speak` then rethrows it. An `Error` is rethrown unchanged. Any other
  exception becomes a `DengjenException` with `ErrorCode.OPERATION_ERROR`, the
  message `speak handler failed` and the exception as its cause.
- A nonblocking `speak` has already returned, so the request only stops.

## Closing a voice

- `close` is idempotent and safe to call from any thread. Every later call on the voice throws a
  `DengjenException` with `ErrorCode.INVALID_HANDLE` and the message `voice is closed`.
- A `close` from another thread waits for the voice's running calls to return. A queued
  nonblocking `speak` that has not started synthesizes nothing and gets one `FINISHED` event.
- A `close` from inside the voice's own `speak` handler returns without waiting. That request
  gets no further event, and the binding releases its callback. When the handler is inside a
  nested `speak`, only the nested request is silenced, and the outer request still ends normally.
- The voice's other requests keep their callbacks until their own `FINISHED` or `ERROR`, which can
  arrive after a `close` made from a handler has returned.
- A second `close` made while the first is still waiting returns at once.
- A handler must not hand `close` to another thread and then wait for that thread. The `close`
  waits for the handler's own call, so both wait until the handler gives up.
- A voice that becomes unreachable without `close` is unloaded by a `Cleaner`. A voice with a
  running request stays reachable. Call `close` instead of relying on the `Cleaner`.

## Known limitations

- **Not yet published** — the coordinates below apply once the first `java-v*`
  release lands; Central Portal namespace verification and release secrets
  are still pending prerequisites. The native `libdengjen` library ships in the separate
  `dengjen-tts-natives` artifact as per-platform classifier jars (`linux-x86_64`, `linux-aarch64`,
  `windows-x64`, `macos-aarch64`). It is published only when the native code changes, so its
  version differs from the binding's (`NATIVES_VERSION` below is the `nativesVersion` in
  `build.gradle.kts` at the binding's tag). Consumers need both the main dependency and a
  `runtimeOnly` dependency on the classifier matching their platform:

  ```kotlin
  implementation("io.github.zirekhq:dengjen-tts:<version>")
  runtimeOnly("io.github.zirekhq:dengjen-tts-natives:<NATIVES_VERSION>:linux-x86_64")
  ```

  `DengjenLib` (via `NativeLibraryLoader`) detects the running platform and
  loads the matching classifier's native library automatically; set
  `-Ddengjen.native.library.path=<file>` to override with a library you
  built or placed yourself.
- **onnxruntime is not bundled** in the classifier jars. Install `onnxruntime` 1.28 or newer
  (the shared library of the official release, or the copy inside the `onnxruntime` pip package)
  and point to it with `-Ddengjen.onnxruntime.path=<file>` or the `ORT_DYLIB_PATH` environment
  variable; otherwise the platform loader search path is used. Set it before the first
  `Voice.load`. See [Choosing an ONNX Runtime](#choosing-an-onnx-runtime) to have it downloaded
  instead.
- Every JVM invocation of a consumer built against this module needs
  `--enable-native-access=ALL-UNNAMED` (or the module-qualified equivalent)
  to avoid a native-access warning — `build.gradle.kts` already adds this
  for the module's own tests; a downstream consumer must add it themselves.
- This is a thin wrapper: `speak`'s callback shape mirrors the C API
  closely rather than offering a fully idiomatic Java redesign
  (`CompletableFuture`, reactive streams).
