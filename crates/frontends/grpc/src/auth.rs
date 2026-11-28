//! Bearer-token authentication for the gRPC server.

use std::fmt;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tonic::{Request, Status};

pub(crate) const AUTH_TOKEN_VAR: &str = "DENGJEN_GRPC_AUTH_TOKEN";

/// Requires `authorization: Bearer <token>` on every request when a token is configured.
#[derive(Clone)]
pub(crate) struct Authenticator {
    token: Option<Arc<[u8]>>,
}

impl fmt::Debug for Authenticator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authenticator")
            .field("enforcing", &self.is_enforcing())
            .finish()
    }
}

/// The token variable is set but holds a value no client could send.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InvalidToken {
    NotUtf8,
    NotVisibleAscii,
}

impl fmt::Display for InvalidToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            Self::NotUtf8 => "is not valid UTF-8",
            Self::NotVisibleAscii => "must contain only visible ASCII characters",
        };
        write!(f, "{AUTH_TOKEN_VAR} {reason}")
    }
}

impl std::error::Error for InvalidToken {}

impl Authenticator {
    /// An unset, empty or whitespace-only token disables the check.
    pub(crate) fn from_lookup(
        lookup: impl Fn(&str) -> Result<Option<String>, InvalidToken>,
    ) -> Result<Self, InvalidToken> {
        lookup(AUTH_TOKEN_VAR)?
            .map(|raw| raw.trim().to_owned())
            .filter(|token| !token.is_empty())
            .map(|token| match token.bytes().all(|b| b.is_ascii_graphic()) {
                true => Ok(Arc::from(token.into_bytes())),
                false => Err(InvalidToken::NotVisibleAscii),
            })
            .transpose()
            .map(|token| Self { token })
    }

    pub(crate) fn from_env() -> Result<Self, InvalidToken> {
        Self::from_lookup(|name| match std::env::var(name) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(InvalidToken::NotUtf8),
        })
    }

    pub(crate) fn is_enforcing(&self) -> bool {
        self.token.is_some()
    }

    /// Returns the same `UNAUTHENTICATED` status for a missing, malformed or wrong token.
    pub(crate) fn check<T>(&self, request: &Request<T>) -> Result<(), Status> {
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

    pub(crate) fn intercept(&self, request: Request<()>) -> Result<Request<()>, Status> {
        self.check(&request).map(|()| request)
    }
}

fn bearer_token<T>(request: &Request<T>) -> Option<&[u8]> {
    let value = request.metadata().get("authorization")?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const TOKEN: &str = "s3cret-token-value";

    fn build(pairs: &[(&str, &str)]) -> Authenticator {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Authenticator::from_lookup(|name| Ok(map.get(name).cloned())).unwrap()
    }

    fn enforcing() -> Authenticator {
        build(&[(AUTH_TOKEN_VAR, TOKEN)])
    }

    #[test]
    fn an_unreadable_token_is_an_error_not_open_mode() {
        let result = Authenticator::from_lookup(|_| Err(InvalidToken::NotUtf8));
        assert_eq!(result.unwrap_err(), InvalidToken::NotUtf8);
        assert_eq!(
            InvalidToken::NotUtf8.to_string(),
            "DENGJEN_GRPC_AUTH_TOKEN is not valid UTF-8"
        );
    }

    #[test]
    fn a_token_no_client_could_send_is_an_error_not_a_dead_server() {
        for token in ["sëcret", "two words", "tab\tinside", "nul\u{0}"] {
            let result = Authenticator::from_lookup(|_| Ok(Some(token.to_owned())));
            assert_eq!(
                result.unwrap_err(),
                InvalidToken::NotVisibleAscii,
                "{token:?}"
            );
        }
    }

    fn request_with(header: Option<&str>) -> Request<()> {
        let mut request = Request::new(());
        if let Some(value) = header {
            request
                .metadata_mut()
                .insert("authorization", value.parse().unwrap());
        }
        request
    }

    fn rejection(auth: &Authenticator, header: Option<&str>) -> Status {
        auth.intercept(request_with(header)).unwrap_err()
    }

    #[test]
    fn unset_token_lets_every_request_through() {
        let auth = build(&[]);
        assert!(!auth.is_enforcing());
        assert!(auth.intercept(request_with(None)).is_ok());
        assert!(auth
            .intercept(request_with(Some("Bearer anything")))
            .is_ok());
    }

    #[test]
    fn blank_token_counts_as_unset() {
        let auth = build(&[(AUTH_TOKEN_VAR, "  \t ")]);
        assert!(!auth.is_enforcing());
        assert!(auth.intercept(request_with(None)).is_ok());
    }

    #[test]
    fn matching_bearer_token_passes() {
        let header = format!("Bearer {TOKEN}");
        assert!(enforcing().intercept(request_with(Some(&header))).is_ok());
    }

    #[test]
    fn scheme_is_case_insensitive_and_the_configured_token_is_trimmed() {
        let auth = build(&[(AUTH_TOKEN_VAR, &format!(" {TOKEN}\n"))]);
        let header = format!("bearer {TOKEN}");
        assert!(auth.intercept(request_with(Some(&header))).is_ok());
    }

    #[test]
    fn missing_header_is_unauthenticated() {
        let status = rejection(&enforcing(), None);
        assert_eq!(status.code(), tonic::Code::Unauthenticated);
    }

    #[test]
    fn wrong_scheme_wrong_token_and_empty_token_are_rejected_alike() {
        let auth = enforcing();
        let wrong_scheme = format!("Basic {TOKEN}");
        let cases = [
            wrong_scheme.as_str(),
            "Bearer wrong",
            "Bearer ",
            "Bearer",
            TOKEN,
        ];
        let statuses: Vec<(tonic::Code, String)> = cases
            .iter()
            .map(|header| rejection(&auth, Some(header)))
            .map(|status| (status.code(), status.message().to_owned()))
            .collect();
        let expected = (
            tonic::Code::Unauthenticated,
            "Missing or invalid credentials".to_owned(),
        );
        assert!(statuses.iter().all(|status| *status == expected));
    }

    #[test]
    fn token_prefix_and_extension_are_rejected() {
        let auth = enforcing();
        let prefix = format!("Bearer {}", &TOKEN[..TOKEN.len() - 1]);
        let extended = format!("Bearer {TOKEN}x");
        assert!(auth.intercept(request_with(Some(&prefix))).is_err());
        assert!(auth.intercept(request_with(Some(&extended))).is_err());
    }

    #[test]
    fn debug_output_never_contains_the_token() {
        let shown = format!("{:?}", enforcing());
        assert!(!shown.contains(TOKEN));
        assert!(shown.contains("enforcing: true"));
    }
}
