# MeloTTS tests

These tests use only public API.

| File in `melotts/` | What it pins | Rules |
|---|---|---|
| `tokens.rs` | `phone:tone` text, ids, tones, unknown symbols | 023, 112, 215 |
| `synthesis.rs` | speakers, parameters, batches, other model methods | 024, 170 |
| `config.rs` | fields, types, paths, error text | 089 |
| `loading.rs` | load order, network errors and outputs | 089, 116 |
| `phonemize.rs` | both features, on and off | 023 |
| `tracing_targets.rs` | log target, spans, one error per failure | none |
| `real_voices.rs` | the real English voice | none |
| `approved_changes.rs` | links, separate weights, missing symbols (Unix only) | 089, 112 |

`synthetic_inference.rs` runs one synthesis on an echo network.

## Run

```sh
cargo test -p dengjen-tts-melotts --features espeak,pinyin
```

The `espeak` tests need `DENGJEN_ESPEAKNG_DATA_DIRECTORY`.

`real_voices.rs` speaks with the voice that `DENGJEN_MELOTTS_TEST_VOICE_CONFIG` names.
Without the variable, the test skips. A named voice that fails to load fails the test.
The test expects one specific voice; see [`.github/CONTRIBUTING.md`](../../../../../.github/CONTRIBUTING.md).

## Fixtures

- `fixtures/*.onnx`: echo networks. The audio is the network's inputs. Regenerate with
  `uv run --with onnx --with numpy python tests/fixtures/generate_echo_models.py`.
- `fixtures/g2pw_ignores_mask.onnx`: copy of `ignores_mask.onnx` from the pinyin phonemizer tests.
  The test writes the dictionaries around it. No character is polyphonic, so it never runs.

## Add a case

Build a voice with `Voice::new("echo")`, change it with `set` or `without`, and compare
with `echoed(ids, tones, speaker, scales)`. Name the rule in the function name.
Never store eSpeak output: compare with `dengjen_phonemizer::phonemize` at run time.

## Known defects the tests pin

- #880: unknown symbols are dropped without a warning.
- #881: `default_speaker_id` is not checked against the speakers.
- #882: noise and length scales are not range-checked.
- #883: two speaker names with one id show a random one of the names.

## Not covered

- A real pinyin model.
- Links out of the folder for files inside `model_dir`.
- A swap race for `model_dir`.
- Session builder failures and the `cuda`, `coreml` and `directml` features.
- The exact category for `model.onnx/`: the path check may change it.
