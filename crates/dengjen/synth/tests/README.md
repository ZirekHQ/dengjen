# dengjen-tts tests

These tests pin the behaviour of the crate through its public API.

| File | Pins |
|---|---|
| `model_type.rs` | RULE-156: spellings, detection, loader hand-off |
| `output_settings.rs` | RULE-034/035/036/217: rate, volume, pitch, silence, trim, fade |
| `sentence_streams.rs` | RULE-174/219: lazy, parallel, batched order, grouping, errors |
| `realtime.rs` | RULE-037/173/175/218/219: chunk growth, cancel, dropped stream, long quiet start, panics, start errors |
| `file_output.rs` | RULE-117: `synthesize_to_file` WAV layout and failures |
| `api.rs` | Batch size, pool, delegation, auto traits |
| `tracing.rs` | Spans and the `chunk_ready` event |
| `properties.rs` | Property tests |
| `real_voices.rs` | Real Piper voices |
| `approved_changes.rs` | RULE-156 (non-string `model_type`), RULE-036 (one shaping path), RULE-219 (realtime ends at its first error) |

## Run

    cargo test -p dengjen-tts

`real_voices.rs` needs two Piper voices in `crates/dengjen/synth/models/`, or in the folder that `DENGJEN_TTS_TEST_VOICES` names:

- `std/model.onnx` and `std/model.onnx.json`
- `rt/encoder.onnx`, `rt/decoder.onnx` and `rt/config.json`

A test prints a line that starts with `skipping: no voice files` and passes only when the variable is unset and no file of its voice exists. An incomplete voice fails the test. To see the skip lines, run:

    cargo test -p dengjen-tts --test real_voices -- --nocapture

## Add a case

1. Pick the file for the behaviour.
2. Build the model with `Fake` and `Sentence` from `common/mod.rs`.
3. Name the test `ruleNNN_what_it_pins` and assert literal numbers.

## Behaviour to know

- The stereo fade runs per sample, not per frame.
- A NaN in the body of a sentence passes through when no config is set.
- Neutral speed is 10 percent. The speed and pitch processor is not an exact passthrough at that setting.
- The processor's output depends on how its input is split, for some speed and pitch values. Compare realtime with one-shot samples only at settings that do not depend on the split.
