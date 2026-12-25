# libdengjen integration tests

These tests pin the behaviour of the C API. Some test names start with `ruleNNN_`, the id of the behaviour rule they pin.

## Run

```sh
cargo test -p libdengjen --no-fail-fast
```

`ort_dylib_set_once` and `ort_dylib_after_init` need `--features ort-dylib`.

| Variable | Effect |
|---|---|
| `LIBDENGJEN_TEST_PIPER_STD` | Path to a standard Piper voice config. Unset: `real_voice` tests print a skip message and pass. Set but the voice fails to load: the test fails. |
| `LIBDENGJEN_TEST_PIPER_RT` | The same, for a realtime voice config. |

## Layout

- `support/mod.rs`: scripted model, event log, voice registration and helpers.
- `log_*.rs`: one test binary each, because the log callback registers once per process. `log_silent` has its own harness (`harness = false`).

## Add a case

1. Write the test with literal inputs and literal expected outputs.
2. Give any concurrency test a timeout (`within_deadline`, `wait_until`).
3. Use a unique temporary directory per test and gate Unix-only calls.
4. Keep leaked values reachable with `leak_kept`, so LeakSanitizer accepts them.
