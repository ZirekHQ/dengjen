# dengjen-speechd tests

| File | Covers |
| --- | --- |
| `session.rs` | protocol session through the public API |
| `module.rs` | the `sd_dengjen` binary |
| `voices.rs` | voice listing and choice |
| `engine.rs` | the Piper backend; two tests need a real voice |

Run them:

    cargo test -p dengjen-speechd

`engine.rs` reads `DENGJEN_SPEECHD_TEST_VOICES_DIR`, a voices directory that holds
`piper/ku_TR-berfin_renas-medium`. The tests work on a copy. Without the variable, the tests that
need the voice print a skip line and pass. With it, a voice that does not load fails the test:

    DENGJEN_SPEECHD_TEST_VOICES_DIR=$HOME/.local/share/dengjen/voices \
      cargo test -p dengjen-speechd --test engine -- --nocapture

To add a case, add a row to the matching table-driven test.
