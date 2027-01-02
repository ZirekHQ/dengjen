# Dengjen

[Project board](https://github.com/orgs/ZirekHQ/projects/1) — live roadmap and status for this repo's issues.

A cross-platform Rust engine for neural speech models: text to speech and speech recognition.

## Features

* **Models**: [Piper](https://github.com/rhasspy/piper), [Kokoro](https://github.com/hexgrad/kokoro), and [MeloTTS](https://github.com/myshell-ai/MeloTTS) ONNX voices
* **Phonemization**: eSpeak-ng (100+ languages, IPA output) and Arabic diacritization via `libtashkeel`
* **Multi-speaker voices**: select by `speaker_id`
* **Streaming synthesis**: chunked output (`chunk_size`/`chunk_padding`) and a realtime gRPC stream
* **Prosody control**: rate, pitch, and volume via a Rust port of [Sonic](https://github.com/waywardgeek/sonic) in `dengjen-audio-ops`
* **Synthesis modes**: lazy, parallel, and batched, selectable per request; realtime for the voices that support it
* **Speech recognition**: offline Kurmanji recognition in `dengjen-stt`, on [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) with Omnilingual CTC models (300M int8 by default, 1B int8 for higher accuracy, and a v2 build of each; see `dengjen_stt::catalogue`). Reachable through the C API (`libdengjen-stt`), the gRPC `Recognize` RPC, the Go `stt` package, the Android AAR, and the Apple XCFramework's opt-in `stt` build. Recognition is offline: there are no streaming partial results.
* **Bindings**: native Rust, C-API (`libdengjen`), Python (`pydengjen`), Go and Java bindings over the C API (see `bindings/go` and `bindings/java`), gRPC (any language over the wire), and a CLI

RHVoice-style formant/statistical synthesis is a different synthesis paradigm from
this engine's neural-ONNX pipeline and isn't planned.

## What each model supports

|  | Piper | Kokoro | MeloTTS |
| --- | --- | --- | --- |
| Lazy, parallel, batched modes | Yes | Yes | Yes |
| Realtime streaming | Voices whose manifest sets `"streaming": true` | Yes, by chunking an already synthesized sentence | No |
| Speakers | Manifest speaker map | Presets from the manifest's `voices` list | Manifest speaker map |
| Rate, pitch, volume, silence | Yes | Yes | Yes |
| Tunable inference knobs | `noise_scale`, `length_scale`, `noise_w` | None | `noise_scale`, `length_scale`, `noise_scale_w` |
| Phonemizers | eSpeak-ng, raw text, Hebrew, pinyin, Kurmanji, Japanese OpenJTalk; Arabic diacritization via `libtashkeel` | eSpeak-ng, language chosen by the voice name prefix (Japanese via `jpreprocess` with the `japanese` feature) | eSpeak-ng (`en`, `es`, `fr`, `ja`, `ko`) or pinyin (`zh`) |

The Hebrew and pinyin phonemizers are opt-in Cargo features (`hebrew`, `pinyin`) that no frontend in this repository enables by default, so the prebuilt `dengjen-tts-grpc` server and the `pydengjen` wheels do not include them; embedding the Rust crates lets you enable them. The `japanese` Cargo feature enables `jpreprocess`-based Japanese phonemization for Piper (`"phoneme_type": "openjtalk"`) and Kokoro (`j*` presets) when `DENGJEN_JA_DICT_DIR` points at a `jpreprocess` `v0.17.0` NAIST-jdic directory, and is enabled in the prebuilt `dengjen-tts-grpc` server. The `kurmanji` feature is on by default in the `capi`, `cli`, `grpc` and `python` frontends: Piper voices whose espeak voice is `ku` are phonemized by [eDeng](https://github.com/ZirekHQ/eDeng)'s Kurmanji pack instead of eSpeak-ng unless the voice config sets `"kurmanji_use_espeak": true`. The `dengjen-phonemizer` crate holds the table that sends each language to eSpeak-ng or eDeng. A Piper voice trained on eDeng's phonemes picks eDeng with `"phoneme_type": "edeng"`; other Piper voices follow the table. Kokoro and MeloTTS pin eSpeak-ng. Arabic diacritization (the `tashkeel` feature) is enabled by default in every frontend this repository publishes.

## Documentation

The documentation lives at <https://zirekhq.github.io/dengjen/next/index.html>:

- [Overview and crate list](https://zirekhq.github.io/dengjen/next/index.html)
- [Windows voice](https://zirekhq.github.io/dengjen/next/windows-voice.html), for NVDA, Narrator and other SAPI5 programs
- [Linux voice](https://zirekhq.github.io/dengjen/next/speech-dispatcher.html), for Orca and other Speech Dispatcher programs
- [Get started with the gRPC server](https://zirekhq.github.io/dengjen/next/start-grpc.html)
- [Get started with Python](https://zirekhq.github.io/dengjen/next/start-python.html)
- [Build from source](https://zirekhq.github.io/dengjen/next/installation.html): the workspace build and the eSpeak-ng data directory
- [Usage](https://zirekhq.github.io/dengjen/next/usage.html): synthesize from the command line
- [Choosing and tuning a model backend](https://zirekhq.github.io/dengjen/next/voices.html)
- [Streaming synthesis and the gRPC frontend](https://zirekhq.github.io/dengjen/next/streaming.html)
- [Phonemizer language coverage](https://zirekhq.github.io/dengjen/next/phonemizers.html)
- [Architecture](https://zirekhq.github.io/dengjen/next/architecture.html)
- [Testing](https://zirekhq.github.io/dengjen/next/testing.html)

To contribute, see [CONTRIBUTING.md](.github/CONTRIBUTING.md).

## Code signing policy

The Windows SAPI5 voice installer is currently unsigned, so Windows SmartScreen warns when you run
it; the [SAPI5 voice guide](crates/frontends/sapi/README.md#windows-smartscreen-warning) explains
how to check its SHA-256 and run it. Signing is tracked in
[#574](https://github.com/ZirekHQ/dengjen/issues/574). See the [code signing policy](CODE_SIGNING_POLICY.md)
for what will be signed, who approves it, and the privacy statement.

## License

Licensed under the GNU General Public License v3.0 or later (GPL-3.0-or-later) — see
[LICENSE](LICENSE). dengjen originated as a fork of [Sonata](https://github.com/mush42/sonata) by
Musharraf Omer, originally MIT-licensed; see [NOTICE](NOTICE) for project history and third-party
attributions.

---

## 💝 Support This Project

If this repository saves you time and effort, please consider supporting it!

- ⭐ [Star on GitHub](https://github.com/ZirekHQ/dengjen)
- 🐦 [Share on Twitter](https://twitter.com/intent/tweet?text=dengjen%20-%20a%20cross-platform%20Rust%20engine%20for%20neural%20TTS%20models&url=https%3A%2F%2Fgithub.com%2FZirekHQ%2Fdengjen)
- 💼 [Share on LinkedIn](https://www.linkedin.com/sharing/share-offsite/?url=https%3A%2F%2Fgithub.com%2FZirekHQ%2Fdengjen)
- 💖 [Support on Open Collective](https://opencollective.com/zirek)

