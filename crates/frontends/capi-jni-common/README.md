# dengjen-capi-jni-common

Shared JNI helpers for the dengjen Android bindings, used by `dengjen-capi-jni-tts` and
`dengjen-capi-jni-stt`. Not published to crates.io.

- `guard`: runs a closure and turns a panic into a `Failure` instead of unwinding into the JVM.
- `exception`: throws a `Failure` as a Java exception and converts Java strings.
- `attach`: runs a closure on a thread registered with the JVM.
