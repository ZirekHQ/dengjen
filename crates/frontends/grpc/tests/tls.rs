//! Black-box tests of the server's TLS configuration.

mod common;

use common::{
    launch_with_own_tls, set_mode, tls_channel, tls_files, Server, Started, TlsFiles, TLS_CERT_VAR,
    TLS_EPHEMERAL_VAR, TLS_KEY_VAR,
};
use dengjen_tts_grpc::grpc::dengjen_grpc_client::DengjenGrpcClient;
use dengjen_tts_grpc::grpc::Empty;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;
use tonic::transport::Channel;

/// Longer than the server's limit for a TLS handshake.
const HANG_UP_DEADLINE: Duration = Duration::from_secs(30);

fn text(path: &Path) -> &str {
    path.to_str().expect("UTF-8 temp path")
}

/// The stderr line of a server that must refuse to start with these TLS variables.
fn refusal(vars: &[(&str, &str)], default_token: bool) -> String {
    match launch_with_own_tls(vars, default_token) {
        Started::Exited { code, stderr } => {
            assert_ne!(code, Some(0), "stderr:\n{stderr}");
            let line = stderr.lines().find_map(|line| line.strip_prefix("Error: "));
            line.unwrap_or_else(|| panic!("no error line in:\n{stderr}"))
                .to_owned()
        }
        Started::Listening(server) => panic!("server started on port {}", server.port),
    }
}

fn refusal_of_pair(cert: &Path, key: &Path) -> String {
    refusal(
        &[(TLS_CERT_VAR, text(cert)), (TLS_KEY_VAR, text(key))],
        true,
    )
}

fn pair() -> (tempfile::TempDir, TlsFiles) {
    let dir = tempfile::tempdir().expect("temp dir");
    let files = tls_files(dir.path());
    (dir, files)
}

#[tokio::test]
async fn a_client_that_trusts_the_certificate_completes_a_call() {
    let server = Server::start(&[]);
    let mut client = server.connect().await;

    let reply = client.rpc.get_dengjen_version(client.req(Empty {})).await;

    let version = reply.expect("call over TLS").into_inner().version;
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn a_client_that_trusts_another_certificate_cannot_connect() {
    let server = Server::start(&[]);
    let (_dir, other) = pair();

    let channel = tls_channel(server.port, &other.cert_pem).await;

    let error = channel.expect_err("handshake with an untrusted certificate");
    let cause = format!("{error:?}");
    assert!(
        cause.contains("UnknownIssuer") || cause.contains("BadSignature"),
        "{cause}"
    );
}

#[tokio::test]
async fn a_plaintext_client_cannot_call_a_tls_server() {
    let server = Server::start(&[]);
    let channel = Channel::from_shared(format!("http://127.0.0.1:{}", server.port))
        .expect("endpoint")
        .connect_lazy();

    let reply = DengjenGrpcClient::new(channel)
        .get_dengjen_version(Empty {})
        .await;

    let status = reply.expect_err("plaintext call");
    // A status the server sent has no source; a transport failure does.
    assert!(std::error::Error::source(&status).is_some(), "{status:?}");
}

#[test]
fn a_token_without_tls_stops_startup() {
    assert_eq!(
        refusal(&[], true),
        "DENGJEN_GRPC_AUTH_TOKEN needs TLS: set DENGJEN_GRPC_TLS_CERT and DENGJEN_GRPC_TLS_KEY \
         to PEM files, or unset the token and set DENGJEN_GRPC_ALLOW_UNAUTHENTICATED=1"
    );
}

#[test]
fn one_tls_variable_without_the_other_stops_startup() {
    let (_dir, files) = pair();
    let rule = "set both DENGJEN_GRPC_TLS_CERT and DENGJEN_GRPC_TLS_KEY, or neither";

    assert_eq!(
        refusal(&[(TLS_CERT_VAR, text(&files.cert))], true),
        format!("DENGJEN_GRPC_TLS_KEY is not set: {rule}")
    );
    assert_eq!(
        refusal(&[(TLS_KEY_VAR, text(&files.key))], true),
        format!("DENGJEN_GRPC_TLS_CERT is not set: {rule}")
    );
}

#[test]
fn a_missing_file_stops_startup() {
    let (dir, files) = pair();
    let missing = dir.path().join("missing.pem");
    let cause = std::fs::File::open(&missing).expect_err("missing file");

    assert_eq!(
        refusal_of_pair(&missing, &files.key),
        format!("DENGJEN_GRPC_TLS_CERT: cannot read the file: {cause}")
    );
    assert_eq!(
        refusal_of_pair(&files.cert, &missing),
        format!("DENGJEN_GRPC_TLS_KEY: cannot read the file: {cause}")
    );
}

#[test]
fn a_file_that_is_not_pem_stops_startup() {
    let (dir, files) = pair();
    let junk = dir.path().join("junk.pem");
    std::fs::write(&junk, "not a PEM file").expect("junk file");
    set_mode(&junk, 0o600);

    assert_eq!(
        refusal_of_pair(&junk, &files.key),
        "DENGJEN_GRPC_TLS_CERT is not a PEM certificate"
    );
    assert_eq!(
        refusal_of_pair(&files.cert, &junk),
        "DENGJEN_GRPC_TLS_KEY is not a PEM private key"
    );
}

#[test]
fn a_key_of_another_certificate_stops_startup() {
    let (_dir, files) = pair();
    let (_other_dir, other) = pair();

    assert_eq!(
        refusal_of_pair(&files.cert, &other.key),
        "DENGJEN_GRPC_TLS_KEY is not the private key of the certificate in DENGJEN_GRPC_TLS_CERT"
    );
}

#[cfg(unix)]
#[test]
fn a_key_that_group_or_others_can_read_stops_startup() {
    let (_dir, files) = pair();

    for mode in [0o640, 0o604] {
        set_mode(&files.key, mode);
        assert_eq!(
            refusal_of_pair(&files.cert, &files.key),
            "DENGJEN_GRPC_TLS_KEY: group or others can read the file; run chmod 600 on it",
            "mode {mode:o}"
        );
    }
}

#[tokio::test]
async fn the_opt_out_with_a_pair_still_serves_tls_only() {
    let (_dir, files) = pair();
    let vars = [
        ("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED", "1"),
        (TLS_CERT_VAR, text(&files.cert)),
        (TLS_KEY_VAR, text(&files.key)),
    ];
    let Started::Listening(server) = launch_with_own_tls(&vars, false) else {
        panic!("server refused a valid pair");
    };
    let channel = tls_channel(server.port, &files.cert_pem)
        .await
        .expect("connect over TLS");

    let reply = DengjenGrpcClient::new(channel)
        .get_dengjen_version(Empty {})
        .await;

    let version = reply.expect("call over TLS").into_inner().version;
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

fn ephemeral(default_token: bool) -> Server {
    let mut vars = vec![(TLS_EPHEMERAL_VAR, "1")];
    if !default_token {
        vars.push(("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED", "1"));
    }
    match launch_with_own_tls(&vars, default_token) {
        Started::Listening(server) => server,
        Started::Exited { code, stderr } => {
            panic!("server exited with {code:?}; stderr:\n{stderr}")
        }
    }
}

#[tokio::test]
async fn a_client_that_trusts_the_printed_certificate_completes_a_call() {
    let server = ephemeral(true);
    let mut client = server.connect().await;

    let reply = client.rpc.get_dengjen_version(client.req(Empty {})).await;

    let version = reply.expect("call over TLS").into_inner().version;
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn the_printed_certificate_is_not_trusted_by_another_run() {
    let server = ephemeral(true);
    let other = ephemeral(true).tls_cert.clone().expect("certificate line");

    let channel = tls_channel(server.port, &other).await;

    let error = channel.expect_err("certificate of another run");
    let cause = format!("{error:?}");
    assert!(
        cause.contains("UnknownIssuer") || cause.contains("BadSignature"),
        "{cause}"
    );
}

#[tokio::test]
async fn an_ephemeral_server_without_a_token_serves_tls_only() {
    let server = ephemeral(false);
    let channel = Channel::from_shared(format!("http://127.0.0.1:{}", server.port))
        .expect("endpoint")
        .connect_lazy();

    let reply = DengjenGrpcClient::new(channel)
        .get_dengjen_version(Empty {})
        .await;

    let status = reply.expect_err("plaintext call");
    assert!(std::error::Error::source(&status).is_some(), "{status:?}");
    assert!(server.tls_cert.is_some(), "certificate line");
}

#[test]
fn the_ephemeral_option_with_a_file_variable_stops_startup() {
    let (_dir, files) = pair();
    for (name, path) in [(TLS_CERT_VAR, &files.cert), (TLS_KEY_VAR, &files.key)] {
        assert_eq!(
            refusal(&[(TLS_EPHEMERAL_VAR, "1"), (name, text(path))], true),
            "DENGJEN_GRPC_TLS_EPHEMERAL generates the certificate: unset DENGJEN_GRPC_TLS_CERT \
             and DENGJEN_GRPC_TLS_KEY, or unset DENGJEN_GRPC_TLS_EPHEMERAL",
            "{name}"
        );
    }
}

#[test]
fn an_ephemeral_value_other_than_1_stops_startup() {
    assert_eq!(
        refusal(&[(TLS_EPHEMERAL_VAR, "yes")], true),
        "DENGJEN_GRPC_TLS_EPHEMERAL must be 1 or unset"
    );
}

/// Asserts that the server ends the connection of a client that sends `opening`, then nothing.
fn assert_hang_up_after(server: &Server, opening: &[u8]) {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).expect("connect");
    stream
        .set_read_timeout(Some(HANG_UP_DEADLINE))
        .expect("read timeout");
    stream.write_all(opening).expect("send the opening bytes");

    match stream.read(&mut [0; 64]) {
        Ok(received) => assert_eq!(received, 0, "the server sent data"),
        Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset, "{error}"),
    }
}

#[test]
fn a_client_that_never_starts_the_handshake_is_disconnected() {
    assert_hang_up_after(&Server::start(&[]), &[]);
}

#[test]
fn a_client_that_stops_during_the_handshake_is_disconnected() {
    let header_of_a_512_byte_handshake_record = [0x16, 3, 1, 2, 0];

    assert_hang_up_after(&ephemeral(true), &header_of_a_512_byte_handshake_record);
}
