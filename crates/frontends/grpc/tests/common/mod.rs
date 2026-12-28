//! Shared helpers: the black-box server harness and a fixture HTTP server.
//!
//! Every fixture credential here is a fake value.

use dengjen_tts_grpc::grpc::dengjen_grpc_client::DengjenGrpcClient;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use tonic::transport::{Certificate, Channel, ClientTlsConfig};
use tonic::{Request, Status};

pub const FAKE_TOKEN: &str = "fake-test-token-0000-padding-0000";
const SERVER_BIN: &str = env!("CARGO_BIN_EXE_dengjen-tts-grpc");
pub const PIPER_VOICE_VAR: &str = "DENGJEN_TEST_PIPER_VOICE";
pub const UNLOADED_KEY: &str = "0123456789abcdef";

/// The absolute path of the real Piper voice config, or `None` (with a printed note) when the
/// variable is unset. A variable that is set but names a missing file fails the test.
pub fn piper_voice() -> Option<PathBuf> {
    let Some(raw) = std::env::var_os(PIPER_VOICE_VAR) else {
        println!("SKIP real-voice test: {PIPER_VOICE_VAR} is not set");
        return None;
    };
    let path = PathBuf::from(raw);
    assert!(
        path.is_file(),
        "{PIPER_VOICE_VAR} points at `{}`, which is not a file",
        path.display()
    );
    Some(std::path::absolute(path).unwrap())
}

pub const TLS_CERT_VAR: &str = "DENGJEN_GRPC_TLS_CERT";
pub const TLS_KEY_VAR: &str = "DENGJEN_GRPC_TLS_KEY";
pub const TLS_EPHEMERAL_VAR: &str = "DENGJEN_GRPC_TLS_EPHEMERAL";

fn pem_of(der_base64: &str) -> String {
    format!("-----BEGIN CERTIFICATE-----\n{der_base64}\n-----END CERTIFICATE-----\n")
}

/// A self-signed pair for `localhost` and `127.0.0.1`, written under `dir`.
pub struct TlsFiles {
    pub cert_pem: String,
    pub cert: PathBuf,
    pub key: PathBuf,
}

pub fn tls_files(dir: &std::path::Path) -> TlsFiles {
    let names = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    let pair = rcgen::generate_simple_self_signed(names).expect("self-signed pair");
    let cert_pem = pair.cert.pem();
    let cert = dir.join("server.crt");
    let key = dir.join("server.key");
    std::fs::write(&cert, &cert_pem).expect("certificate file");
    std::fs::write(&key, pair.signing_key.serialize_pem()).expect("key file");
    set_mode(&key, 0o600);
    TlsFiles {
        cert_pem,
        cert,
        key,
    }
}

#[cfg(unix)]
pub fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("set mode");
}

#[cfg(not(unix))]
pub fn set_mode(_path: &std::path::Path, _mode: u32) {}

/// A channel to `port` that trusts only `cert_pem`.
pub async fn tls_channel(port: u16, cert_pem: &str) -> Result<Channel, tonic::transport::Error> {
    dengjen_tts_grpc::tls::install_crypto_provider();
    let tls = ClientTlsConfig::new().ca_certificate(Certificate::from_pem(cert_pem));
    Channel::from_shared(format!("https://127.0.0.1:{port}"))
        .expect("endpoint")
        .tls_config(tls)?
        .connect()
        .await
}

pub struct Server {
    child: Child,
    pub port: u16,
    pub token: Option<String>,
    pub tls_cert: Option<String>,
    pub dir: tempfile::TempDir,
}

pub enum Started {
    Listening(Server),
    Exited { code: Option<i32>, stderr: String },
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the server, adding a generated TLS pair when a token is in use.
pub fn launch(vars: &[(&str, &str)], default_token: bool) -> Started {
    let vars: Vec<_> = vars.iter().map(|(k, v)| (*k, OsStr::new(v))).collect();
    launch_os(&vars, default_token)
}

/// [`launch`] with values that may not be valid Unicode.
pub fn launch_os(vars: &[(&str, &OsStr)], default_token: bool) -> Started {
    let wants_tls = default_token || vars.iter().any(|(k, _)| *k == "DENGJEN_GRPC_AUTH_TOKEN");
    spawn(vars, default_token, wants_tls)
}

/// Starts with exactly the TLS variables in `vars`, even when a token is set.
pub fn launch_with_own_tls(vars: &[(&str, &str)], default_token: bool) -> Started {
    let vars: Vec<_> = vars.iter().map(|(k, v)| (*k, OsStr::new(v))).collect();
    spawn(&vars, default_token, false)
}

fn spawn(vars: &[(&str, &OsStr)], default_token: bool, with_tls: bool) -> Started {
    let dir = tempfile::tempdir().expect("temp dir");
    let stderr_path = dir.path().join("stderr.log");
    let stderr = std::fs::File::create(&stderr_path).expect("stderr file");
    let mut cmd = Command::new(SERVER_BIN);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("DENGJEN_GRPC") {
            cmd.env_remove(name);
        }
    }
    cmd.env("DENGJEN_GRPC_SERVER_PORT", "0");
    let mut token = None;
    if default_token {
        cmd.env("DENGJEN_GRPC_AUTH_TOKEN", FAKE_TOKEN);
        token = Some(FAKE_TOKEN.to_owned());
    }
    let mut tls_cert = None;
    if with_tls {
        let files = tls_files(dir.path());
        cmd.env(TLS_CERT_VAR, &files.cert);
        cmd.env(TLS_KEY_VAR, &files.key);
        tls_cert = Some(files.cert_pem);
    }
    for (name, value) in vars {
        cmd.env(name, value);
        if *name == "DENGJEN_GRPC_AUTH_TOKEN" {
            token = value.to_str().map(str::to_owned);
        }
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(stderr))
        .spawn()
        .expect("spawn the server binary");
    let stdout = child.stdout.take().expect("stdout pipe");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let next_line = || rx.recv_timeout(Duration::from_secs(90));
    let mut first = next_line();
    let printed = first
        .as_ref()
        .ok()
        .and_then(|line| line.strip_prefix("DENGJEN_GRPC_TLS_CERT_DER="))
        .map(pem_of);
    if printed.is_some() {
        assert!(
            vars.iter().any(|(k, _)| *k == TLS_EPHEMERAL_VAR),
            "a certificate line without {TLS_EPHEMERAL_VAR}"
        );
        tls_cert = printed;
        first = next_line();
    }
    match first {
        Ok(line) => {
            let port = line
                .strip_prefix("DENGJEN_GRPC_LISTENING port=")
                .unwrap_or_else(|| panic!("first stdout line is not the announcement: {line:?}"))
                .parse::<u16>()
                .unwrap_or_else(|_| panic!("announcement port is not a number: {line:?}"));
            Started::Listening(Server {
                child,
                port,
                token,
                tls_cert,
                dir,
            })
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let code = child.wait().ok().and_then(|status| status.code());
            let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
            Started::Exited { code, stderr }
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let _ = child.kill();
            panic!("server printed no announcement within 90 s");
        }
    }
}

impl Server {
    /// Starts with the fake token and port 0; `vars` override.
    pub fn start(vars: &[(&str, &str)]) -> Server {
        match launch(vars, true) {
            Started::Listening(server) => server,
            Started::Exited { code, stderr } => {
                panic!("server exited with {code:?} before announcing; stderr:\n{stderr}")
            }
        }
    }

    /// Starts with no token configured; the caller supplies the authentication variables.
    pub fn start_without_token(vars: &[(&str, &str)]) -> Server {
        match launch(vars, false) {
            Started::Listening(server) => server,
            Started::Exited { code, stderr } => {
                panic!("server exited with {code:?} before announcing; stderr:\n{stderr}")
            }
        }
    }

    pub async fn connect(&self) -> Client {
        let channel = match &self.tls_cert {
            Some(cert_pem) => tls_channel(self.port, cert_pem).await,
            None => {
                Channel::from_shared(format!("http://127.0.0.1:{}", self.port))
                    .expect("endpoint")
                    .connect()
                    .await
            }
        }
        .expect("connect to the server");
        Client {
            rpc: DengjenGrpcClient::new(channel),
            token: self.token.clone(),
        }
    }
}

/// Runs the server expecting it to refuse to start; returns (exit code, stderr).
pub fn expect_startup_failure(vars: &[(&str, &str)], default_token: bool) -> (Option<i32>, String) {
    match launch(vars, default_token) {
        Started::Exited { code, stderr } => {
            assert_ne!(
                code,
                Some(0),
                "exit code must be non-zero; stderr:\n{stderr}"
            );
            (code, stderr)
        }
        Started::Listening(server) => {
            panic!(
                "server started on port {} but was expected to refuse",
                server.port
            )
        }
    }
}

pub struct Client {
    pub rpc: DengjenGrpcClient<Channel>,
    pub token: Option<String>,
}

impl Client {
    pub fn req<T>(&self, message: T) -> Request<T> {
        let mut request = Request::new(message);
        if let Some(token) = &self.token {
            request.metadata_mut().insert(
                "authorization",
                format!("Bearer {token}").parse().expect("header"),
            );
        }
        request
    }
}

pub fn req_with_authorization<T>(message: T, authorization: Option<&str>) -> Request<T> {
    let mut request = Request::new(message);
    if let Some(value) = authorization {
        request
            .metadata_mut()
            .insert("authorization", value.parse().expect("header value"));
    }
    request
}

pub fn status_of<T>(result: Result<T, Status>) -> Status {
    match result {
        Err(status) => status,
        Ok(_) => panic!("expected an error status, got success"),
    }
}

/// The status of a server-streaming RPC that must fail, whether at call time or as the first item.
pub async fn stream_status<T>(
    result: Result<tonic::Response<tonic::Streaming<T>>, Status>,
) -> Status {
    match result {
        Err(status) => status,
        Ok(response) => match response.into_inner().message().await {
            Err(status) => status,
            Ok(_) => panic!("expected the stream to fail"),
        },
    }
}

/// Drains a server-streaming RPC and returns the status that ends it; fails if it ends cleanly.
pub async fn stream_final_status<T>(
    result: Result<tonic::Response<tonic::Streaming<T>>, Status>,
) -> Status {
    match result {
        Err(status) => status,
        Ok(response) => {
            let mut stream = response.into_inner();
            loop {
                match stream.message().await {
                    Err(status) => return status,
                    Ok(Some(_)) => continue,
                    Ok(None) => panic!("expected the stream to end with an error"),
                }
            }
        }
    }
}

pub fn assert_status(status: &Status, code: tonic::Code, message: &str) {
    assert_eq!(
        (status.code(), status.message()),
        (code, message),
        "unexpected status {status:?}"
    );
}

/// Serves fixed byte bodies over HTTP on 127.0.0.1; no third-party network is involved.
pub struct FixtureHttp {
    pub port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl FixtureHttp {
    pub fn serve(routes: HashMap<String, Vec<u8>>) -> FixtureHttp {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        let port = listener.local_addr().expect("addr").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => handle_connection(stream, &routes),
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        FixtureHttp {
            port,
            stop,
            handle: Some(handle),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

impl Drop for FixtureHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_connection(mut stream: TcpStream, routes: &HashMap<String, Vec<u8>>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&head).into_owned();
    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let range_from = text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("range").then_some(())?;
        value
            .trim()
            .strip_prefix("bytes=")?
            .trim_end_matches('-')
            .parse::<usize>()
            .ok()
    });
    let response = match routes.get(&path) {
        None => {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        }
        Some(body) => {
            let (status, from) = match range_from {
                Some(from) => ("206 Partial Content", from.min(body.len())),
                None => ("200 OK", 0),
            };
            let slice = &body[from..];
            let mut out = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
                slice.len()
            );
            if range_from.is_some() {
                out.push_str(&format!(
                    "Content-Range: bytes {from}-{}/{}\r\n",
                    body.len().saturating_sub(1),
                    body.len()
                ));
            }
            out.push_str("\r\n");
            let mut bytes = out.into_bytes();
            bytes.extend_from_slice(slice);
            bytes
        }
    };
    let _ = stream.write_all(&response);
}

pub const VOICE_KEY: &str = "ku_TR-test-medium";
/// SHA-256 of the three bytes `abc`.
pub const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// A one-voice catalogue in the format the voice manager reads; each file is declared as 3 bytes.
pub fn catalogue_json() -> Vec<u8> {
    let file = format!(r#"{{"size_bytes": 3, "sha256_digest": "{ABC_SHA256}"}}"#);
    format!(
        r#"{{"{VOICE_KEY}": {{"key": "{VOICE_KEY}", "name": "test", "quality": "medium", "num_speakers": 1,
            "language": {{"code": "ku_TR", "family": "ku"}},
            "files": {{"ku/test/a.onnx": {file}, "ku/test/a.onnx.json": {file}, "ku/test/MODEL_CARD": {file}}}}}}}"#
    )
    .into_bytes()
}

/// Routes for the fixture catalogue and its three files; `file_body` is what each file serves.
pub fn voice_routes(file_body: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut routes = HashMap::from([("/voices.json".to_owned(), catalogue_json())]);
    for name in ["a.onnx", "a.onnx.json", "MODEL_CARD"] {
        routes.insert(format!("/files/ku/test/{name}"), file_body.to_vec());
    }
    routes
}

/// Environment that points the server's voice manager at `http` and a fresh directory under `dir`.
pub fn voice_manager_vars(http: &FixtureHttp, dir: &std::path::Path) -> Vec<(String, String)> {
    vec![
        (
            "DENGJEN_GRPC_VOICES_DIR".into(),
            dir.join("voices").display().to_string(),
        ),
        (
            "DENGJEN_GRPC_VOICES_CATALOGUE_URL".into(),
            http.url("/voices.json"),
        ),
        (
            "DENGJEN_GRPC_VOICES_FILES_BASE_URL".into(),
            http.url("/files"),
        ),
    ]
}

pub fn as_refs(vars: &[(String, String)]) -> Vec<(&str, &str)> {
    vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}
