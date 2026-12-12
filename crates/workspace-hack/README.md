# workspace-hack

Unifies dependency features across the workspace so that building one crate does not rebuild shared
dependencies with a different feature set. [`cargo-hakari`](https://docs.rs/cargo-hakari) manages
the dependency list. Not published to crates.io.

After adding, removing or changing the features of a dependency, run `cargo hakari generate` and
commit the result.
