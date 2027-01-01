//! Black-box tests of the limits on connections that send no accepted request.

mod common;

use common::{tls_channel, Client, Server};
use dengjen_tts_grpc::grpc::dengjen_grpc_client::DengjenGrpcClient;
use dengjen_tts_grpc::grpc::Empty;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tonic::transport::Channel;
use tonic::Code;

/// The server's time limit for the first accepted request.
const FIRST_REQUEST_LIMIT: Duration = Duration::from_secs(30);

/// The server's cap on connections that wait for their first accepted request.
const WAITING_CAP: usize = 64;

const HANG_UP_DEADLINE: Duration = Duration::from_secs(45);

/// The client preface, an empty SETTINGS frame and the acknowledgement of the server's SETTINGS.
const HTTP2_OPENING: &[u8] =
    b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0\0\0\0\x04\x01\0\0\0\0";

const HTTP2_PING: &[u8] = b"\0\0\x08\x06\0\0\0\0\0pingping";

/// Forwards connections to a server, so a test sees when the server closes one.
struct Proxy {
    port: u16,
    opened: Arc<AtomicUsize>,
    closed_by_server: mpsc::UnboundedReceiver<()>,
}

impl Proxy {
    async fn to(server: &Server) -> Proxy {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the proxy");
        let port = listener.local_addr().expect("proxy address").port();
        let opened = Arc::new(AtomicUsize::new(0));
        let (closed, closed_by_server) = mpsc::unbounded_channel();
        tokio::spawn(forward_all(listener, server.port, opened.clone(), closed));
        Proxy {
            port,
            opened,
            closed_by_server,
        }
    }

    async fn client(&self, server: &Server) -> Client {
        let cert_pem = server.tls_cert.as_deref().expect("a TLS server");
        let channel = tls_channel(self.port, cert_pem).await.expect("connect");
        Client {
            rpc: DengjenGrpcClient::new(channel),
            token: server.token.clone(),
        }
    }

    async fn assert_closed_at_the_limit(&mut self, start: Instant) {
        tokio::time::timeout(HANG_UP_DEADLINE, self.closed_by_server.recv())
            .await
            .expect("the server kept the connection open");
        assert!(start.elapsed() >= FIRST_REQUEST_LIMIT, "closed too early");
    }
}

async fn forward_all(
    listener: tokio::net::TcpListener,
    server_port: u16,
    opened: Arc<AtomicUsize>,
    closed: mpsc::UnboundedSender<()>,
) {
    while let Ok((client, _)) = listener.accept().await {
        opened.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(forward(client, server_port, closed.clone()));
    }
}

async fn forward(
    client: tokio::net::TcpStream,
    server_port: u16,
    closed: mpsc::UnboundedSender<()>,
) {
    let server = tokio::net::TcpStream::connect(("127.0.0.1", server_port))
        .await
        .expect("connect the proxy");
    let (mut from_client, mut to_client) = client.into_split();
    let (mut from_server, mut to_server) = server.into_split();
    let requests =
        tokio::spawn(async move { tokio::io::copy(&mut from_client, &mut to_server).await });
    let _ = tokio::io::copy(&mut from_server, &mut to_client).await;
    let _ = closed.send(());
    requests.abort();
}

fn open_server() -> Server {
    Server::start_without_token(&[("DENGJEN_GRPC_ALLOW_UNAUTHENTICATED", "1")])
}

fn open_socket(server: &Server) -> TcpStream {
    TcpStream::connect(("127.0.0.1", server.port)).expect("connect")
}

/// Reads until the server closes the connection; `false` when it is still open after `wait`.
fn closes_within(stream: &mut TcpStream, wait: Duration) -> bool {
    stream.set_read_timeout(Some(wait)).expect("read timeout");
    loop {
        match stream.read(&mut [0; 256]) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(error) => match error.kind() {
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => return true,
                ErrorKind::WouldBlock | ErrorKind::TimedOut => return false,
                _ => panic!("{error}"),
            },
        }
    }
}

#[test]
fn a_silent_plaintext_client_is_disconnected() {
    let server = open_server();
    let start = Instant::now();
    let mut stream = open_socket(&server);

    assert!(closes_within(&mut stream, HANG_UP_DEADLINE), "still open");

    assert!(start.elapsed() >= FIRST_REQUEST_LIMIT, "closed too early");
}

#[test]
fn a_client_that_only_sends_pings_is_disconnected() {
    let server = open_server();
    let start = Instant::now();
    let mut stream = open_socket(&server);
    stream.write_all(HTTP2_OPENING).expect("send the opening");

    while !closes_within(&mut stream, Duration::from_secs(1)) {
        assert!(start.elapsed() < HANG_UP_DEADLINE, "still open");
        let _ = stream.write_all(HTTP2_PING);
    }

    assert!(start.elapsed() >= FIRST_REQUEST_LIMIT, "closed too early");
}

fn tls_session(cert_pem: &str) -> ClientConnection {
    let cert = CertificateDer::from_pem_slice(cert_pem.as_bytes()).expect("certificate");
    let mut roots = RootCertStore::empty();
    roots.add(cert).expect("trust the certificate");
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec()];
    let name = ServerName::try_from("localhost").expect("server name");
    ClientConnection::new(Arc::new(config), name).expect("TLS session")
}

#[test]
fn a_client_that_sends_nothing_after_the_tls_handshake_is_disconnected() {
    let server = Server::start(&[]);
    let mut session = tls_session(server.tls_cert.as_deref().expect("a TLS server"));
    let start = Instant::now();
    let mut stream = open_socket(&server);
    while session.is_handshaking() {
        session.complete_io(&mut stream).expect("TLS handshake");
    }

    assert!(closes_within(&mut stream, HANG_UP_DEADLINE), "still open");

    assert!(start.elapsed() >= FIRST_REQUEST_LIMIT, "closed too early");
}

#[tokio::test]
async fn a_tls_client_that_sends_no_request_is_disconnected() {
    let server = Server::start(&[]);
    let mut proxy = Proxy::to(&server).await;
    let start = Instant::now();
    let _client = proxy.client(&server).await;

    proxy.assert_closed_at_the_limit(start).await;
}

#[tokio::test]
async fn a_client_with_a_wrong_token_is_disconnected() {
    let server = Server::start(&[]);
    let mut proxy = Proxy::to(&server).await;
    let start = Instant::now();
    let mut client = proxy.client(&server).await;
    client.token = Some("wrong".to_owned());

    let reply = client.rpc.get_dengjen_version(client.req(Empty {})).await;

    let status = reply.expect_err("a wrong token");
    assert_eq!(status.code(), Code::Unauthenticated);
    proxy.assert_closed_at_the_limit(start).await;
}

#[tokio::test]
async fn a_client_that_made_a_request_keeps_its_connection() {
    let server = Server::start(&[]);
    let mut proxy = Proxy::to(&server).await;
    let mut client = proxy.client(&server).await;
    let first = client.rpc.get_dengjen_version(client.req(Empty {})).await;
    first.expect("the first call");

    tokio::time::sleep(FIRST_REQUEST_LIMIT + Duration::from_secs(5)).await;

    let second = client.rpc.get_dengjen_version(client.req(Empty {})).await;
    second.expect("a call after the limit");
    assert!(proxy.closed_by_server.try_recv().is_err(), "closed");
    assert_eq!(proxy.opened.load(Ordering::SeqCst), 1, "reconnected");
}

#[tokio::test]
async fn a_new_client_replaces_the_oldest_waiting_connection() {
    let server = open_server();
    let mut waiting: Vec<_> = (0..WAITING_CAP).map(|_| open_socket(&server)).collect();

    let channel = Channel::from_shared(format!("http://127.0.0.1:{}", server.port))
        .expect("endpoint")
        .connect()
        .await
        .expect("connect");
    let reply = DengjenGrpcClient::new(channel)
        .get_dengjen_version(Empty {})
        .await;

    reply.expect("a call while the waiting list is full");
    let soon = Duration::from_secs(5);
    assert!(closes_within(&mut waiting[0], soon), "the oldest is open");
    let moment = Duration::from_millis(200);
    assert!(!closes_within(&mut waiting[1], moment), "the second closed");
    let last = &mut waiting[WAITING_CAP - 1];
    assert!(!closes_within(last, moment), "the last closed");
}
