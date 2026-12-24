# Tests for `dengjen-tts-piper`

| File | Tests | Rules |
| --- | --- | --- |
| `id_encoding.rs` | 14 | 002, 026, 112, 215 |
| `model_inputs.rs` | 18 | 002, 025, 027, 033, 111 |
| `config.rs` | 10 (11 with `kurmanji`) | 025, 033, 171, 216 |
| `loading.rs` | 22 | 089, 110, 111, 171 |
| `streaming.rs` | 14 | 002, 031, 032, 115, 116 |
| `interrupt.rs` | 3 | 170 |
| `external_data.rs` | 3 | 089, 171 |
| `real_voices.rs` | 2 | 032, 171 |
| `approved_changes.rs` (Unix) | 4 | 089 |
| `tracing_targets.rs` | 3 | none: log targets that filters name |
| `phonemize_*.rs` | 46 | 026, 028, 029, 030, 089, 113, 114, 172, 216; see `PHONEMIZE.md` |

These files are modules of one test binary, `tests/piper/main.rs`. Two files stay separate:

- `synthetic_inference.rs` runs both models on synthetic networks.
- `phonemize_japanese_env.rs` changes the process environment, so it needs its own process.

## Real voices

`real_voices.rs` needs a `std` voice (`std/model.onnx.json`) and an `rt` voice (`rt/config.json`).
Set `DENGJEN_PIPER_TEST_VOICES` to the folder that holds `std/` and `rt/`.
Without the variable, the tests skip. A named voice that fails to load fails the test.

The sample counts belong to two particular voices.
Streaming matches one-shot exactly on the synthetic decoders.
On the real `rt` voice, the largest sample difference is 0.0036, so the test allows 0.01.

## Fixtures

```sh
uv run --with onnx --with numpy python tests/fixtures/generate_echo_models.py
```

- `echo_*` and `positional*` return their inputs as audio.
- `bad_*` are networks that the loader rejects.
- `frames_encoder*` emits `length_scale` mel frames.
- `frames_decoder*` turns frame `f` into samples `f * hop + k`.
- `slow_loop` runs `length_scale` loop iterations.
- `external_data.onnx` keeps its weights in `external_weights.data`.

To add a case, build a `Voice` from a fixture, change config keys with `set`, and assert literal output.

## Known defects the tests pin

| Behavior | Test |
| --- | --- |
| Unknown symbols are dropped without a log line | `rule215_*` |
| One unmatched language map entry gives language id 0 | `rule025_a_single_unmatched_language_map_entry_gives_id_zero` |
| A failed chunk returns `Err`, then the stream continues after the lost audio | `rule032_a_failed_chunk_yields_an_error_and_its_audio_is_skipped` |
| A partial override resets other values to 0.667, 1.0, 0.8 | `rule033_a_partial_override_resets_other_values_to_global_constants` |
| No range check on scales | `rule033_scales_are_not_range_checked` |
| `default_speaker_id` is not checked against the speaker table | `rule025_default_speaker_id_is_not_checked_against_the_speaker_table` |
| The first three positional input types are not checked at load | `rule110_types_of_the_first_three_inputs_are_not_checked_at_load` |
| A missing `_`, `^` or `$` fails at synthesis, not at load | `rule112_*` |
