//! Bearer-token authentication for every RPC.

use std::fmt;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tonic::{Request, Status};

pub const AUTH_TOKEN_VAR: &str = "DENGJEN_GRPC_AUTH_TOKEN";
pub const ALLOW_UNAUTHENTICATED_VAR: &str = "DENGJEN_GRPC_ALLOW_UNAUTHENTICATED";

/// The shortest token the server accepts.
const MIN_TOKEN_CHARS: usize = 32;

/// Requires `authorization: Bearer <token>` on every request unless the operator opted out.
#[derive(Clone)]
pub struct Authenticator {
    token: Option<Arc<[u8]>>,
}

impl fmt::Debug for Authenticator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authenticator")
            .field("enforcing", &self.is_enforcing())
            .finish()
    }
}

/// Configuration errors that stop the server from starting.
#[derive(PartialEq, Eq)]
pub enum AuthConfigError {
    NotUtf8(&'static str),
    NotVisibleAscii,
    TooShort,
    MissingToken,
    InvalidOptOut,
}

impl fmt::Display for AuthConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8(var) => write!(f, "{var} is not valid UTF-8"),
            Self::NotVisibleAscii => write!(
                f,
                "{AUTH_TOKEN_VAR} must contain only visible ASCII characters"
            ),
            Self::TooShort => write!(
                f,
                "{AUTH_TOKEN_VAR} must be at least {MIN_TOKEN_CHARS} characters"
            ),
            Self::MissingToken => write!(
                f,
                "{AUTH_TOKEN_VAR} is not set: set it to a random token that every client sends as \
                 `authorization: Bearer <token>`, or set {ALLOW_UNAUTHENTICATED_VAR}=1 to let any \
                 local process call this server"
            ),
            Self::InvalidOptOut => write!(f, "{ALLOW_UNAUTHENTICATED_VAR} must be 1 or unset"),
        }
    }
}

// `main` returns this error, and Rust prints a returned error with `Debug`.
impl fmt::Debug for AuthConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for AuthConfigError {}

type Lookup<'a> = dyn Fn(&'static str) -> Result<Option<String>, AuthConfigError> + 'a;

impl Authenticator {
    /// A non-blank opt-out other than `1` is always an error. A set token wins over the opt-out,
    /// and without a token the opt-out must be `1`.
    pub fn from_lookup(
        lookup: impl Fn(&'static str) -> Result<Option<String>, AuthConfigError>,
    ) -> Result<Self, AuthConfigError> {
        match (configured_token(&lookup)?, opted_out(&lookup)?) {
            (Some(token), _) => Ok(Self { token: Some(token) }),
            (None, true) => Ok(Self { token: None }),
            (None, false) => Err(AuthConfigError::MissingToken),
        }
    }

    pub fn from_env() -> Result<Self, AuthConfigError> {
        Self::from_lookup(|name| match std::env::var(name) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(AuthConfigError::NotUtf8(name)),
        })
    }

    pub fn is_enforcing(&self) -> bool {
        self.token.is_some()
    }

    /// Returns the same `UNAUTHENTICATED` status for a missing, malformed or wrong token.
    pub fn check<T>(&self, request: &Request<T>) -> Result<(), Status> {
        let Some(expected) = self.token.as_deref() else {
            return Ok(());
        };
        let presented = bearer_token(request).unwrap_or_default();
        if bool::from(presented.ct_eq(expected)) {
            Ok(())
        } else {
            Err(Status::unauthenticated("Missing or invalid credentials"))
        }
    }

    pub fn intercept(&self, request: Request<()>) -> Result<Request<()>, Status> {
        self.check(&request).map(|()| request)
    }
}

fn trimmed_value(
    lookup: &Lookup<'_>,
    var: &'static str,
) -> Result<Option<String>, AuthConfigError> {
    Ok(lookup(var)?
        .map(|raw| raw.trim().to_owned())
        .filter(|value| !value.is_empty()))
}

fn configured_token(lookup: &Lookup<'_>) -> Result<Option<Arc<[u8]>>, AuthConfigError> {
    trimmed_value(lookup, AUTH_TOKEN_VAR)?
        .map(checked_token)
        .transpose()
}

fn checked_token(token: String) -> Result<Arc<[u8]>, AuthConfigError> {
    if !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(AuthConfigError::NotVisibleAscii);
    }
    if token.len() < MIN_TOKEN_CHARS {
        return Err(AuthConfigError::TooShort);
    }
    Ok(Arc::from(token.into_bytes()))
}

fn opted_out(lookup: &Lookup<'_>) -> Result<bool, AuthConfigError> {
    match trimmed_value(lookup, ALLOW_UNAUTHENTICATED_VAR)?.as_deref() {
        None => Ok(false),
        Some("1") => Ok(true),
        Some(_) => Err(AuthConfigError::InvalidOptOut),
    }
}

fn bearer_token<T>(request: &Request<T>) -> Option<&[u8]> {
    let value = request.metadata().get("authorization")?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim().as_bytes())
}
