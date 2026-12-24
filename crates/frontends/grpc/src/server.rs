//! Process startup: reads the configuration, binds the local port, announces readiness and serves.

use crate::auth::Authenticator;
use crate::config::env_lookup;
use crate::grpc::dengjen_grpc_server::DengjenGrpcServer;
use crate::limits::Limits;
use crate::recognition::{load_transcriber, stt_config_from_lookup, Transcriber};
use crate::service::DengjenGrpcService;
use crate::startup::{
    init_runtime, listen_port, listening_announcement, log_authentication_mode, setup_logging,
};
use crate::voice_roots::VoiceRoots;
use crate::voices::{open_store, voices_config_from_lookup, VoiceStore};
use std::error::Error;
use std::io::Write;
use std::net::Ipv4Addr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Server;

/// Everything read from the environment; any invalid value stops startup before the bind.
struct Startup {
    transcriber: Option<Arc<dyn Transcriber>>,
    voice_store: Option<Arc<dyn VoiceStore>>,
    authenticator: Authenticator,
    voice_roots: VoiceRoots,
    port: u16,
    limits: Limits,
}

/// Runs the server until it fails; returns only on a startup or transport error.
pub async fn run() -> Result<(), Box<dyn Error>> {
    setup_logging().map_err(|error| -> Box<dyn Error> { error })?;
    init_runtime()
        .map_err(|error| format!("Could not initialize onnxruntime environment: {error}"))?;
    let startup = configure()?;
    let listener = bind(startup.port).await?;
    log::info!("Dengjen GRPC limits: {:?}", startup.limits);
    serve(startup, listener).await
}

fn configure() -> Result<Startup, Box<dyn Error>> {
    let process_env = |name: &str| std::env::var(name).ok();
    let transcriber = load_transcriber(stt_config_from_lookup(process_env)?)?;
    let voice_store = open_store(voices_config_from_lookup(process_env)?)?;
    let authenticator = Authenticator::from_env()?;
    log_authentication_mode(&authenticator);
    let voice_roots = VoiceRoots::from_env()?;
    log::info!("LoadVoice accepts: {}", voice_roots.describe());
    Ok(Startup {
        transcriber,
        voice_store,
        authenticator,
        voice_roots,
        port: listen_port(env_lookup)?,
        limits: Limits::from_env()?,
    })
}

/// Binds loopback only and prints the announcement once the port is known.
async fn bind(port: u16) -> Result<TcpListener, Box<dyn Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let bound_port = listener.local_addr()?.port();
    println!("{}", listening_announcement(bound_port));
    std::io::stdout().flush()?;
    log::info!("Dengjen GRPC server listening on 127.0.0.1:{bound_port}");
    Ok(listener)
}

async fn serve(startup: Startup, listener: TcpListener) -> Result<(), Box<dyn Error>> {
    let service = DengjenGrpcService::new(startup.limits)
        .with_transcriber(startup.transcriber)
        .with_voice_store(startup.voice_store)
        .with_voice_roots(startup.voice_roots);
    let server = DengjenGrpcServer::new(service)
        .max_decoding_message_size(startup.limits.max_message_bytes)
        .max_encoding_message_size(startup.limits.max_message_bytes);
    let authenticator = startup.authenticator;
    let guarded = InterceptedService::new(server, move |request| authenticator.intercept(request));
    Server::builder()
        .add_service(guarded)
        .serve_with_incoming(TcpListenerStream::new(listener))
        .await?;
    Ok(())
}
