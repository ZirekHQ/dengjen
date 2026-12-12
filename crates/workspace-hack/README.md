# workspace-hack

Unifies dependency features across the workspace, so that building different crates rebuilds fewer
shared dependencies. [`cargo-hakari`](https://docs.rs/cargo-hakari) manages the dependency list for
x86_64 Linux and leaves out `ort` and `ort-sys`. Not published to crates.io.

After adding, removing or changing the features of a dependency, run `cargo hakari generate` and
commit the result.
