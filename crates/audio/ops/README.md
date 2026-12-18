# dengjen-audio-ops

Audio post-processing primitives shared across dengjen-tts's speech synthesis pipeline: sample buffers, Hann windowing, WAV encoding. It re-exports `SonicStream` from `libsonic`, a Rust port of the [Sonic](https://github.com/waywardgeek/sonic) speech rate, pitch, and volume library (Apache-2.0).

Exposes `Audio`/`AudioSamples`/`AudioInfo` sample types alongside functions for writing synthesized audio out as WAV, either to a buffer or to a file.

For interleaved audio, use `overlap_frames_with` and `strip_silent_frames`; `overlap_with` and `strip_silence` work on single samples, so they suit mono audio only. A channel count of 0 counts as 1. Overlaps, fades and the Hann window treat non-finite samples in the processed span as silence.

WAV writing fails when the sample count does not fill whole frames, when the output stream is not at position 0, or when a header value is outside what the format supports.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
