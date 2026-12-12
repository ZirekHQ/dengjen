# dengjen-capi-jni-stt

JNI bindings for the dengjen speech recognizer on Android. Builds `libdengjen_stt_jni`, which
implements the native methods of `io.github.zirekhq.dengjen.android.Recognizer` on top of
`libdengjen-stt`. Not published to crates.io.

[`bindings/android/scripts/build-jni.sh`](../../../bindings/android/scripts/build-jni.sh) builds it
for `arm64-v8a` and `x86_64`.
