# dengjen/synth

Turns a loaded voice model into finished speech. The crate runs a `dengjen-tts-core` model over the sentences of a text and shapes the audio: it trims trailing silence, fades the last 5 ms, and applies speed, volume, pitch and the pause after each sentence.

## Stream modes

| Method | Delivers |
|---|---|
| `synthesize_lazy` | One sentence per read, synthesized on demand |
| `synthesize_parallel` | All sentences, synthesized together before the first result |
| `synthesize_batched` | Sentences in order, synthesized in concurrent groups |
| `synthesize_streamed` | Chunks of each sentence as the model produces them |
| `synthesize_to_file` | A 16-bit WAV file |

All modes shape audio through the same code. With a changed speed or pitch, `synthesize_streamed` gives different samples from the other modes, because the speed and pitch processor depends on how its input is split.

`synthesize_streamed` ends after its first error and drops the audio it still holds back from the failed sentence. The other streams return one result per sentence and continue after a failed sentence. When the synthesis thread pool cannot be built, the parallel stream fails at creation and the batched stream ends after one error.

## Tests

See [`tests/README.md`](tests/README.md).

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
