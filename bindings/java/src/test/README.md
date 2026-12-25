# Java binding tests

Package `io.github.zirekhq.dengjen`. Unit tests are in `src/test`, native-library tests in `src/integrationTest`.

The integration tests read these variables:

- `ORT_DYLIB_PATH`: path to a local `libonnxruntime.so`, so the binding never downloads the pinned runtime.
- `LIBDENGJEN_TEST_PIPER_STD`: std voice config (`model.onnx.json`).
- `LIBDENGJEN_TEST_PIPER_RT`: realtime voice config (`config.json`).

A voice test skips only when its variable is absent. A variable that names a missing file fails the test.

## Adding a case

Name the rule in the method name (`rule106_...`) and assert literal values. Speech byte counts vary between runs, so assert structure (event sequence, even byte count, WAV header fields), not exact sizes.
