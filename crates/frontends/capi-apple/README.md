# libdengjen-apple

One static library that bundles the dengjen C APIs for the Apple XCFramework. Two Rust static
libraries in one app each carry a copy of the Rust runtime and collide at link time. Not published
to crates.io.

`libdengjen` is always included, with the Piper and Kurmanji features.

| Feature | Effect |
|---|---|
| `espeak` | Enables the eSpeak-ng phonemizer |
| `coreml` | Enables the Core ML execution provider |
| `stt` | Adds the `libdengjen-stt` speech recognition API |
| `voices` | Adds the `libdengjen-voices` voice manager API |

No feature is on by default.
[`bindings/apple/scripts/build-xcframework.sh`](../../../bindings/apple/scripts/build-xcframework.sh)
builds the XCFramework from this crate.
