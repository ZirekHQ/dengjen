use super::*;

pub(super) fn setup_logging() -> Result<(), Box<dyn std::error::Error>> {
    // `fmt().init()` installs the LogTracer bridge itself (tracing-subscriber's
    // default "tracing-log" feature) — a separate explicit `LogTracer::init()` call
    // here would double-install the `log` backend and panic with `SetLoggerError`.
    let filter = match std::env::var("DENGJEN_GRPC") {
        Ok(directives) => {
            tracing_subscriber::EnvFilter::try_new(&directives).unwrap_or_else(|err| {
                eprintln!(
                    "warning: ignoring malformed DENGJEN_GRPC ({err}); defaulting to \"info\""
                );
                tracing_subscriber::EnvFilter::new("info")
            })
        }
        Err(_) => tracing_subscriber::EnvFilter::new("info"),
    };
    // stdout carries the listening-port announcement (see `listening_announcement`); logs
    // must go to stderr, matching the `env_logger` default this replaces, or they corrupt
    // that line for anything parsing it.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_env_filter(filter)
        .try_init()
        .map_err(|err| -> Box<dyn std::error::Error> { err })?;
    Ok(())
}

pub(super) fn init_ort_environment() -> ort::Result<()> {
    let cpu_provider = ort::ep::CPU::default().build();
    let environment = ort::init()
        .with_name("dengjen")
        .with_execution_providers([cpu_provider])
        .build()?;
    dengjen_tts_core::install_environment(environment)
}

pub(super) fn resolve_listen_port() -> u16 {
    std::env::var("DENGJEN_GRPC_SERVER_PORT")
        .ok()
        .and_then(|raw_port| raw_port.parse().ok())
        .unwrap_or(DEFAULT_DENGJEN_GRPC_SERVER_PORT)
}

pub(super) fn listening_announcement(port: u16) -> String {
    format!("DENGJEN_GRPC_LISTENING port={port}")
}

pub(super) fn with_authentication(
    server: DengjenGrpcServer<DengjenGrpcService>,
    authenticator: Authenticator,
) -> InterceptedService<DengjenGrpcServer<DengjenGrpcService>, impl Interceptor + Clone> {
    InterceptedService::new(server, move |request| authenticator.intercept(request))
}

pub(super) fn log_authentication_mode(authenticator: &Authenticator) {
    if authenticator.is_enforcing() {
        log::info!("Dengjen GRPC authentication: bearer token required on every call");
    } else {
        log::warn!(
            "{} is not set: any local process can call this server. A future release will refuse to start without it.",
            auth::AUTH_TOKEN_VAR
        );
    }
}
