//! Shared runtime primitives for the dengjen speech engines.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

mod cancellation;
mod confined_folder;
mod confined_path;
mod confined_read;
mod locks;
mod open_beneath;
#[cfg(feature = "ort-providers")]
mod runtime;

pub use cancellation::CancellationToken;
pub use confined_folder::ConfinedFolder;
pub use confined_path::{resolve_within, PathEscapesBase, ResolveWithinError};
pub use confined_read::{read_prefix_within, read_within, ConfinedReadError};
pub use locks::{lock_ignoring_poison, panic_message, read_ignoring_poison, write_ignoring_poison};
#[cfg(feature = "ort-providers")]
pub use runtime::{
    environment, execution_providers, initialize, install_environment, session_builder,
    RuntimeSetup, RuntimeSetupError,
};
