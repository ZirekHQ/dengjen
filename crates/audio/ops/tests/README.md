# dengjen-audio-ops tests

These tests pin the behaviour of the crate through its public API.

## Run

    cargo test -p dengjen-audio-ops

Two Unix tests return early with a message when the process can bypass file permissions (root). Run as a normal user.

## Add a case

1. Pick the file for the module.
2. Start the test name with the behaviour group of the neighbouring tests, for example `rule017_`.
3. Use literal inputs and assert the full output.

No test can observe that the temporary file is synced to disk before the rename.
