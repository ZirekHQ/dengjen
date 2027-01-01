//! Process setup before the server accepts calls: logging, the ONNX Runtime environment and the
//! listening port.

use crate::auth::{Authenticator, ALLOW_UNAUTHENTICATED_VAR};
use crate::config::{non_blank, ConfigError};
use dengjen_core::{initialize, RuntimeSetup, RuntimeSetupError};

pub const DEFAULT_PORT: u16 = 49314;
pub const PORT_VAR: &str = "DENGJEN_GRPC_SERVER_PORT";
const LOG_FILTER_VAR: &str = "DENGJEN_GRPC";
const DEFAULT_LOG_FILTER: &str = "info";

/// Logs go to stderr because stdout carries the [`listening_announcement`] line.
pub fn setup_logging() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_env_filter(log_filter())
        .fmt_fields(crate::log_text::EscapedFields)
        .try_init()
}

fn log_filter() -> tracing_subscriber::EnvFilter {
    let Ok(directives) = std::env::var(LOG_FILTER_VAR) else {
        return tracing_subscriber::EnvFilter::new(DEFAULT_LOG_FILTER);
    };
    tracing_subscriber::EnvFilter::try_new(&directives).unwrap_or_else(|err| {
        eprintln!(
            "warning: ignoring malformed {LOG_FILTER_VAR} ({err}); defaulting to \"{DEFAULT_LOG_FILTER}\""
        );
        tracing_subscriber::EnvFilter::new(DEFAULT_LOG_FILTER)
    })
}

/// Creates the one ONNX Runtime environment that every loaded voice shares. Voices run on the
/// providers this build enables, or on the CPU when it enables none.
pub fn init_runtime() -> Result<(), RuntimeSetupError> {
    initialize(RuntimeSetup::new("dengjen"))
}

/// Reads [`PORT_VAR`]. Unset or blank means [`DEFAULT_PORT`]; `0` lets the OS pick a port.
pub fn listen_port(lookup: impl Fn(&str) -> Option<String>) -> Result<u16, ConfigError> {
    let Some(raw) = non_blank(&lookup, PORT_VAR) else {
        return Ok(DEFAULT_PORT);
    };
    raw.trim().parse().map_err(|_| {
        ConfigError::new(format!(
            "{PORT_VAR} must be a port number from 0 to 65535, got `{raw}`"
        ))
    })
}

/// The stdout line a launcher waits for before it connects.
pub fn listening_announcement(port: u16) -> String {
    format!("DENGJEN_GRPC_LISTENING port={port}")
}

pub fn log_authentication_mode(authenticator: &Authenticator) {
    if authenticator.is_enforcing() {
        log::info!("Dengjen GRPC authentication: bearer token required on every call");
    } else {
        log::warn!(
            "{ALLOW_UNAUTHENTICATED_VAR}=1 turns authentication off: any local process can call this server."
        );
    }
}
