# dengjen-core

Shared runtime primitives for the dengjen speech engines.

- `CancellationToken`: a cloneable flag for cooperative cancellation. One thread calls `cancel`; synthesis loops poll `is_cancelled` between chunks and stop early. Nothing is interrupted mid-chunk.
- `resolve_within`: joins a relative path onto a base directory. It refuses absolute paths, drive prefixes, `..` components and the empty string. It also follows symlinks, dangling ones included, and refuses a path whose target lies outside the directory or that it cannot inspect. Parts that do not exist yet are allowed. The check holds at the time of the call only.
- `read_within`: reads a whole file inside a base directory. On Unix it opens the path one component at a time, so a symlink swapped at any moment cannot make it return bytes from outside the directory. On other platforms it compares the opened file with the file at the resolved path, which leaves a narrow window for a swap.
- `lock_ignoring_poison`, `read_ignoring_poison`, `write_ignoring_poison`: lock guards that survive a panicking holder; callers must tolerate whatever state it left behind.
- `panic_message`: renders a caught panic payload as text.

With the `ort-providers` feature, the crate also owns the process-wide ONNX Runtime environment:

- `initialize(RuntimeSetup)` builds and installs it under one lock, and fails if one is already in place. `RuntimeSetup` takes the environment name and the execution providers; with the `ort-dylib` feature it also takes the path of the ONNX Runtime shared library. A process loads one library: after a failed `initialize` that got as far as loading it, a different library is refused.
- `environment` creates a default environment on first use when nothing was initialized. `session_builder` builds sessions on it with the execution providers given to `initialize`, or the feature defaults. Idle threads of those sessions sleep instead of spinning.
- `install_environment` installs an environment built by the caller. If that environment has a global thread pool, sessions use the pool and its spin setting. Prefer `initialize`.
- `execution_providers` lists the providers of the `cuda`, `directml` and `coreml` features, in that order. With none of them enabled, ONNX Runtime stays on its CPU provider.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
