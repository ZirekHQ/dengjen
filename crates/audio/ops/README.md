# dengjen-audio-ops

Audio post-processing primitives shared across dengjen-tts's speech synthesis pipeline: sample buffers, Hann windowing, WAV encoding. It re-exports `SonicStream` from `libsonic`, a Rust port of the [Sonic](https://github.com/waywardgeek/sonic) speech rate, pitch, and volume library (Apache-2.0).

Exposes `Audio`/`AudioSamples`/`AudioInfo` sample types alongside functions for writing synthesized audio out as WAV, either to a buffer or to a file.

For interleaved audio, use the frame methods: `overlap_frames_with`, `strip_silent_frames`, `fade_in_frames`, `fade_out_frames`, `crossfade_frames` and `apply_hanning_window_frames`. Their sample-level counterparts suit mono audio only. The frame methods and `Audio::duration_ms` treat a channel count of 0 as 1; the WAV writers reject 0, so pass 1 for mono data. Overlaps, fades and the Hann window treat non-finite samples in the processed span as silence.

WAV writing fails when the sample count does not fill whole frames or exceeds what a WAV file can hold, when the samples cannot be held in memory, when the output stream is not at position 0, or when a header value is outside what the format supports.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
