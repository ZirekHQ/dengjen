# Characterization tests for `dengjen-tts-kokoro`

The tests pin the behavior of the crate, including the known defects listed below.

| File | Tests | Rules |
| --- | --- | --- |
| `tokens.rs` | 15 | 019, 215 |
| `voice_styles.rs` | 12 | 022, 109 |
| `config.rs` | 11 | 089, 109 |
| `loading.rs` | 15 | 079, 089, 109 |
| `synthesis.rs` | 15 | 019, 022, 169 |
| `streaming.rs` | 10 | 079 |
| `tracing_targets.rs` | 5 | none: log targets that filters name |
| `real_voices.rs` | 3 | 022, 079, 169 |
| `approved_changes.rs` (Unix) | 16 | 089, 109 |
| `phonemize*.rs` | 6 without features, 39 with `espeak`, 22 with `japanese`, 54 with both | 020, 021, 214 |

These files are modules of one test binary, `tests/kokoro/main.rs`. Five files stay separate:

- `synthetic_inference.rs` and `streaming_synthesis.rs` use the `synthetic_kokoro.onnx` network.
- `e2e_real_voice.rs` needs a real voice.
- `config_working_directory.rs` (1 test, rule 109) changes the working directory, so it needs its own
  process.
- `phonemize_japanese_env.rs` (13 tests, `japanese`) changes the process environment, so it needs its
  own process.

The unit tests in `src` cover what the public API does not show, such as the order of the 17 eSpeak
substitutions, the Japanese rewrites of `K` and `ᵝ`, and a voice change between two pieces (rule 169).

## Run

Run `cargo test -p dengjen-tts-kokoro` with each of the four feature sets: none, `espeak`, `japanese`,
`espeak,japanese`.

- `espeak` needs eSpeak NG data (`DENGJEN_ESPEAKNG_DATA_DIRECTORY`). No eSpeak output is stored: the
  tests compare with the output at run time.
- `japanese` needs `DENGJEN_JA_DICT_DIR`. A missing dictionary fails the tests in `kokoro/` and
  `phonemize_japanese_env.rs`.

## Real voice

`real_voices.rs` and `rule020_only_two_output_symbols_are_missing_from_the_model_vocabulary` need the
Kokoro v1.0 voice with all its speakers. Set `DENGJEN_KOKORO_TEST_VOICE_CONFIG` to its `config.json`.
Without the variable these tests print `SKIP` and pass. A configured voice that fails to load fails them.
The sample count belongs to this voice.

`e2e_real_voice.rs` runs with any Kokoro voice. CI runs it with its one-speaker voice.

## Fixtures

```sh
uv run --with onnx --with numpy python tests/fixtures/generate_echo_models.py
```

- `echo` returns its inputs as audio: token ids, first and last style value, speed.
- `echo_renamed` is `echo` with other input names. `echo_style` returns the whole style row.
- `two_outputs` and `int_output` have a second output and an integer output.
- `fails_on_high_ids` fails at run time for a high token id.
- `constant_outside` is the network that must never load from outside the folder.
- `external_data` keeps its weights in `external_weights.data`.

## Known defects pinned as they are

| Behavior | Issue | Test |
| --- | --- | --- |
| The speed is always 1.0 | #871 | `rule019_parameters_are_stored_but_the_speed_stays_one` |
| Length marks are deleted for every language | #872 | `rule021_length_mark_is_deleted` |
| The style row is two higher than the reference | #873 | `rule022_the_row_is_the_framed_length_minus_one_capped_at_509` |
| A voice change can mix two voices in one sentence | #874 | `rule169_the_voice_is_read_again_for_each_piece_of_one_sentence` |
| Unknown symbols are dropped without a warning | #875 | `rule215_unknown_symbols_are_dropped_without_an_error` |
| Japanese output holds `ʑ` and `ʷ`, which the v1.0 vocabulary lacks | #876 | `rule020_only_two_output_symbols_are_missing_from_the_model_vocabulary` |
| The minus sign is not read in Japanese | #877 | `rule020_digits_are_read_as_words` |
| An ASCII quote always becomes a closing quote in Japanese | #878 | `rule020_ascii_quotes_close_on_both_sides` |
| A leading space in long text becomes a piece of its own | #879 | `rule019_a_leading_space_becomes_a_piece_of_its_own` |

## Not covered here

- The error for a network without outputs, and tensor construction errors: no valid network causes them.
- A swap test for the vocabulary file.
- Windows: these tests ran on Linux only.
