//! Process startup: reads the configuration, binds the local port, announces readiness and serves.

use crate::auth::Authenticator;
use crate::config::env_lookup;
use crate::connection::{AcceptedMark, WaitingConnections};
use crate::grpc::dengjen_grpc_server::DengjenGrpcServer;
use crate::limits::Limits;
use crate::recognition::{load_transcriber, stt_config_from_lookup, Transcriber};
use crate::service::DengjenGrpcService;
use crate::startup::{
    init_runtime, listen_port, listening_announcement, log_authentication_mode, setup_logging,
};
use crate::tls::{install_crypto_provider, server_tls};
use crate::voice_roots::VoiceRoots;
use crate::voices::{open_store, voices_config_from_lookup, VoiceStore};
use dengjen_voices::{resolve_voices_dir, Config, STT_MODEL_TYPE, VOICES_DIR_ENV};
use std::error::Error;
use std::ffi::OsString;
use std::io::Write;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tokio_stream::StreamExt;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Server;
use tonic::{Request, Status};

/// Everything read from the environment; any invalid value stops startup before the bind.
struct Startup {
    transcriber: Option<Arc<dyn Transcriber>>,
    voice_store: Option<Arc<dyn VoiceStore>>,
    authenticator: Authenticator,
    transport: Server,
    certificate_line: Option<String>,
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
    let listener = bind(startup.port, startup.certificate_line.as_deref()).await?;
    log::info!("Dengjen GRPC limits: {:?}", startup.limits);
    serve(startup, listener).await
}

fn configure() -> Result<Startup, Box<dyn Error>> {
    let process_env = |name: &str| std::env::var(name).ok();
    let transcriber = load_transcriber(stt_config_from_lookup(process_env)?)?;
    let voices_config = voices_config_from_lookup(process_env)?;
    let voices_dir = managed_voices_dir(
        voices_config.as_ref(),
        std::env::var_os(VOICES_DIR_ENV),
        dirs::data_dir(),
    );
    let voice_store = open_store(voices_config)?;
    let authenticator = Authenticator::from_env()?;
    log_authentication_mode(&authenticator);
    let (transport, certificate_line) = transport(authenticator.is_enforcing())?;
    let voice_roots = VoiceRoots::from_env()?.or_managed(voices_dir);
    log::info!("LoadVoice accepts: {}", voice_roots.describe());
    Ok(Startup {
        transcriber,
        voice_store,
        authenticator,
        transport,
        certificate_line,
        voice_roots,
        port: listen_port(env_lookup)?,
        limits: Limits::from_env()?,
    })
}

/// The server builder, TLS only when TLS is configured, and the certificate line to announce.
fn transport(token_in_use: bool) -> Result<(Server, Option<String>), Box<dyn Error>> {
    let Some(tls) = server_tls(|name| std::env::var_os(name), token_in_use)? else {
        log::info!("Dengjen GRPC transport: plaintext");
        return Ok((Server::builder(), None));
    };
    install_crypto_provider();
    log::info!("Dengjen GRPC transport: TLS only");
    let server = Server::builder().tls_config(tls.config)?;
    Ok((server, tls.certificate_line))
}

/// The directory `LoadVoice` is confined to when no roots are configured: the voice manager's,
/// unless it holds speech recognition models. `env` is the value of [`VOICES_DIR_ENV`].
fn managed_voices_dir(
    config: Option<&Config>,
    env: Option<OsString>,
    data_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    let configured = config
        .filter(|config| config.model_type != STT_MODEL_TYPE)
        .map(|config| config.voices_dir.clone());
    let env = env.filter(|dir| !dir.is_empty()).map(PathBuf::from);
    resolve_voices_dir(configured, env, data_dir)
}

/// Binds loopback only and prints the announcement once the port is known, after any certificate
/// line, so a reader that has the port also has the certificate.
async fn bind(port: u16, certificate_line: Option<&str>) -> Result<TcpListener, Box<dyn Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let bound_port = listener.local_addr()?.port();
    if let Some(line) = certificate_line {
        println!("{line}");
    }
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
    let guarded = InterceptedService::new(server, move |request| admit(&authenticator, request));
    let waiting = WaitingConnections::default();
    let incoming = TcpListenerStream::new(listener).map(move |io| io.map(|io| waiting.guard(io)));
    let mut transport = startup.transport;
    transport
        .add_service(guarded)
        .serve_with_incoming(incoming)
        .await?;
    Ok(())
}

/// Checks the request's token and, when it is accepted, ends the wait of its connection.
fn admit(authenticator: &Authenticator, request: Request<()>) -> Result<Request<()>, Status> {
    let request = authenticator.intercept(request)?;
    if let Some(mark) = request.extensions().get::<AcceptedMark>() {
        mark.set();
    }
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager(model_type: &str) -> Config {
        Config {
            voices_dir: PathBuf::from("manager"),
            model_type: model_type.to_owned(),
            catalogue_url: String::new(),
            files_base_url: String::new(),
        }
    }

    fn voices_dir(config: Option<&Config>, env: Option<&str>) -> Option<PathBuf> {
        managed_voices_dir(config, env.map(OsString::from), Some(PathBuf::from("data")))
    }

    #[test]
    fn the_voice_manager_directory_comes_first() {
        let piper = manager("piper");
        assert_eq!(
            voices_dir(Some(&piper), Some("env")),
            Some("manager".into())
        );
    }

    #[test]
    fn a_directory_of_recognition_models_is_never_opened_to_load_voice() {
        let stt = manager(STT_MODEL_TYPE);
        let platform = PathBuf::from("data").join("dengjen").join("voices");
        assert_eq!(voices_dir(Some(&stt), Some("env")), Some("env".into()));
        assert_eq!(voices_dir(Some(&stt), None), Some(platform));
        assert_eq!(managed_voices_dir(Some(&stt), None, None), None);
    }

    #[test]
    fn a_blank_environment_directory_counts_as_unset() {
        let platform = PathBuf::from("data").join("dengjen").join("voices");
        assert_eq!(voices_dir(None, Some("env")), Some("env".into()));
        assert_eq!(voices_dir(None, Some("")), Some(platform));
    }
}
