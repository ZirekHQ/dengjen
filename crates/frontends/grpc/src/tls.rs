//! TLS for the listening port, from PEM files or from a certificate generated at startup.

use crate::auth::{ALLOW_UNAUTHENTICATED_VAR, AUTH_TOKEN_VAR};
use crate::config::ConfigError;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;
use tonic::transport::{Identity, ServerTlsConfig};

pub const CERT_VAR: &str = "DENGJEN_GRPC_TLS_CERT";
pub const KEY_VAR: &str = "DENGJEN_GRPC_TLS_KEY";

pub const EPHEMERAL_VAR: &str = "DENGJEN_GRPC_TLS_EPHEMERAL";

/// The line that hands a generated certificate to the process that started the server.
const CERT_LINE_PREFIX: &str = "DENGJEN_GRPC_TLS_CERT_DER=";

/// How long a new connection may take to finish the TLS handshake before the server closes it.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the server serves TLS with.
pub struct Tls {
    pub config: ServerTlsConfig,
    /// The stdout line naming a generated certificate; `None` for a certificate from files.
    pub certificate_line: Option<String>,
}

/// The TLS settings, or `None` for plaintext when no TLS variable is set and no token is in use.
pub fn server_tls(
    lookup: impl Fn(&str) -> Option<OsString>,
    token_in_use: bool,
) -> Result<Option<Tls>, ConfigError> {
    let path = |name: &str| configured_path(&lookup, name);
    let pair = (path(CERT_VAR), path(KEY_VAR));
    if ephemeral_requested(&lookup)? {
        return match pair {
            (None, None) => generated().map(Some),
            _ => Err(ConfigError::new(format!(
                "{EPHEMERAL_VAR} generates the certificate: unset {CERT_VAR} and {KEY_VAR}, or \
                 unset {EPHEMERAL_VAR}"
            ))),
        };
    }
    match pair {
        (Some(cert), Some(key)) => {
            checked_identity(cert, key).map(|identity| Some(serving(identity, None)))
        }
        (Some(_), None) => Err(half_configured(KEY_VAR)),
        (None, Some(_)) => Err(half_configured(CERT_VAR)),
        (None, None) if token_in_use => Err(ConfigError::new(format!(
            "{AUTH_TOKEN_VAR} needs TLS: set {CERT_VAR} and {KEY_VAR} to PEM files, or unset the \
             token and set {ALLOW_UNAUTHENTICATED_VAR}=1"
        ))),
        (None, None) => Ok(None),
    }
}

fn serving(identity: Identity, certificate_line: Option<String>) -> Tls {
    Tls {
        config: ServerTlsConfig::new()
            .identity(identity)
            .timeout(HANDSHAKE_TIMEOUT),
        certificate_line,
    }
}

fn ephemeral_requested(lookup: &impl Fn(&str) -> Option<OsString>) -> Result<bool, ConfigError> {
    let raw = lookup(EPHEMERAL_VAR).unwrap_or_default();
    match raw.to_string_lossy().trim() {
        "" => Ok(false),
        "1" => Ok(true),
        _ => Err(ConfigError::new(format!(
            "{EPHEMERAL_VAR} must be 1 or unset"
        ))),
    }
}

/// A self-signed certificate for the loopback names; its private key is never written to disk.
fn generated() -> Result<Tls, ConfigError> {
    let names = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    let pair = rcgen::generate_simple_self_signed(names)
        .map_err(|error| ConfigError::new(format!("cannot generate a certificate: {error}")))?;
    let cert_pem = pair.cert.pem();
    // The PEM body is the base64 of the DER bytes.
    let der_base64: String = cert_pem
        .lines()
        .filter(|line| !line.starts_with('-'))
        .collect();
    let identity = Identity::from_pem(cert_pem, pair.signing_key.serialize_pem());
    Ok(serving(
        identity,
        Some(format!("{CERT_LINE_PREFIX}{der_base64}")),
    ))
}

/// Installs `aws-lc-rs` as the process's TLS provider unless one is already installed; rustls cannot
/// choose because two are compiled in.
pub fn install_crypto_provider() {
    let _ = aws_lc_rs::default_provider().install_default();
}

fn configured_path(lookup: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    lookup(name)
        .filter(|raw| !raw.to_string_lossy().trim().is_empty())
        .map(PathBuf::from)
}

fn half_configured(missing: &str) -> ConfigError {
    ConfigError::new(format!(
        "{missing} is not set: set both {CERT_VAR} and {KEY_VAR}, or neither"
    ))
}

fn checked_identity(cert: PathBuf, key: PathBuf) -> Result<Identity, ConfigError> {
    let cert_pem = read(CERT_VAR, open(CERT_VAR, cert)?)?;
    let key_file = open(KEY_VAR, key)?;
    require_owner_only(&key_file)?;
    let key_pem = read(KEY_VAR, key_file)?;
    check_pair(&cert_pem, &key_pem)?;
    Ok(Identity::from_pem(cert_pem, key_pem))
}

fn open(var: &str, path: PathBuf) -> Result<File, ConfigError> {
    File::open(path).map_err(|error| unreadable(var, &error))
}

fn read(var: &str, mut file: File) -> Result<Vec<u8>, ConfigError> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| unreadable(var, &error))?;
    Ok(bytes)
}

fn unreadable(var: &str, error: &std::io::Error) -> ConfigError {
    ConfigError::new(format!("{var}: cannot read the file: {error}"))
}

#[cfg(unix)]
fn require_owner_only(key: &File) -> Result<(), ConfigError> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = key
        .metadata()
        .map_err(|error| unreadable(KEY_VAR, &error))?;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(ConfigError::new(format!(
            "{KEY_VAR}: group or others can read the file; run chmod 600 on it"
        )));
    }
    Ok(())
}

#[cfg(not(unix))]
fn require_owner_only(_key: &File) -> Result<(), ConfigError> {
    Ok(())
}

/// The messages never carry file content.
fn check_pair(cert_pem: &[u8], key_pem: &[u8]) -> Result<(), ConfigError> {
    let chain: Vec<_> = CertificateDer::pem_slice_iter(cert_pem)
        .collect::<Result<_, _>>()
        .ok()
        .filter(|chain: &Vec<_>| !chain.is_empty())
        .ok_or_else(|| ConfigError::new(format!("{CERT_VAR} is not a PEM certificate")))?;
    let key = PrivateKeyDer::from_pem_slice(key_pem)
        .map_err(|_| ConfigError::new(format!("{KEY_VAR} is not a PEM private key")))?;
    match CertifiedKey::from_der(chain, key, &aws_lc_rs::default_provider()) {
        Ok(_) => Ok(()),
        Err(rustls::Error::InconsistentKeys(_)) => Err(ConfigError::new(format!(
            "{KEY_VAR} is not the private key of the certificate in {CERT_VAR}"
        ))),
        Err(error) => Err(ConfigError::new(format!(
            "{CERT_VAR} and {KEY_VAR} cannot be used together: {error}"
        ))),
    }
}
