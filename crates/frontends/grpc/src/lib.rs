//! The Dengjen gRPC server: speech synthesis, recognition and voice management on a local,
//! authenticated port.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

#[allow(clippy::double_must_use)]
pub mod grpc {
    tonic::include_proto!("dengjen_grpc");
}

mod admission;
pub mod auth;
pub mod config;
pub mod error;
pub mod limits;
mod log_text;
mod options;
pub mod recognition;
mod rpc;
pub mod server;
pub mod service;
pub mod startup;
#[cfg(feature = "test-support")]
pub mod testing;
pub mod voice_roots;
pub mod voices;

pub use service::voice_key_of;
