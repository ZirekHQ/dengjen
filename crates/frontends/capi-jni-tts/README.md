# dengjen-capi-jni-tts

JNI bindings for the dengjen text-to-speech engine on Android. Builds `libdengjen_tts_jni`, which
implements the native methods of `io.github.zirekhq.dengjen.android.Voice` on top of
`libdengjen`, with the Piper and Kurmanji features. Not published to crates.io.

| Feature | Effect | Default |
|---|---|---|
| `ort-dylib` | Loads ONNX Runtime from a shared library at run time | yes |
| `espeak` | Enables the eSpeak-ng phonemizer, which every voice with `"phoneme_type": "espeak"` needs, Kurmanji voices included | no |
| `self-test` | Adds the native methods of the `SelfTest` class | no |

[`bindings/android/scripts/build-jni.sh`](../../../bindings/android/scripts/build-jni.sh) builds it
for `arm64-v8a` and `x86_64`.
