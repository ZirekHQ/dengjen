# dengjen-gtk tests

These tests use the library API of `dengjen_gtk`.

| File | Area | Needs a voice |
| --- | --- | --- |
| `prosody.rs` | slider to engine rate and pitch | no |
| `voices.rs` | voices directory, config path, installed voices | no |
| `voices_banner.rs` | `list_voices` errors and the voices banner | no |
| `text.rs` | `char_offset`, `start_index`, `skip_target` | no |
| `reading.rs` | `readable`: sentence spans outside the text are left out | no |
| `source.rs` | opening a file and reading the clipboard | no |
| `session.rs` | the window's reaction to speech events | no |
| `reader.rs` | the `Reader` state machine with fake `Synth` and `Output` | no |
| `playback.rs` | the save thread, the `Silent` output and the playing-clip mark | no |
| `engine.rs` | real synthesis and WAV output | yes |

## Run

```sh
cd apps/linux
cargo test
```

`engine.rs` tests read `DENGJEN_GTK_TEST_VOICES_DIR`, a voices directory that holds
`piper/ku_TR-berfin_renas-medium`. Unset, they print a skip line and pass. Set, a voice that fails
to load fails the test. A run that proves the engine needs the variable:

```sh
DENGJEN_GTK_TEST_VOICES_DIR=$HOME/.local/share/dengjen/voices cargo test --test engine -- --nocapture
```

The tests only read the voices directory; they write to `tempfile` directories.

## Add a case

1. Work out the expected value by hand.
2. Add a `#[test]` to the matching file with a literal input and a literal expected output.
3. For a reader case, push results onto `SynthState.results` and drive the player with
   `Rig::finish_clip`.

`reader.rs` builds an `EngineError` in one helper, `engine_error`.
