//! Bearer-token authentication for the gRPC server.

use std::fmt;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tonic::{Request, Status};

pub(crate) const AUTH_TOKEN_VAR: &str = "DENGJEN_GRPC_AUTH_TOKEN";
pub(crate) const ALLOW_UNAUTHENTICATED_VAR: &str = "DENGJEN_GRPC_ALLOW_UNAUTHENTICATED";

/// Requires `authorization: Bearer <token>` on every request unless the operator opted out.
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

/// Configuration errors that stop the server from starting.
#[derive(PartialEq, Eq)]
pub(crate) enum AuthConfigError {
    NotUtf8(&'static str),
    NotVisibleAscii,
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

// Debug mirrors Display because `main` returns this error, and Rust prints a returned error with `Debug`.
impl fmt::Debug for AuthConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for AuthConfigError {}

type Lookup<'a> = dyn Fn(&'static str) -> Result<Option<String>, AuthConfigError> + 'a;

impl Authenticator {
    /// A non-blank opt-out other than `1` is always an error. A set token wins over the opt-out, and without
    /// a token the opt-out must be `1`.
    pub(crate) fn from_lookup(
        lookup: impl Fn(&'static str) -> Result<Option<String>, AuthConfigError>,
    ) -> Result<Self, AuthConfigError> {
        match (configured_token(&lookup)?, opted_out(&lookup)?) {
            (Some(token), _) => Ok(Self { token: Some(token) }),
            (None, true) => Ok(Self { token: None }),
            (None, false) => Err(AuthConfigError::MissingToken),
        }
    }

    pub(crate) fn from_env() -> Result<Self, AuthConfigError> {
        Self::from_lookup(|name| match std::env::var(name) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(AuthConfigError::NotUtf8(name)),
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
        .map(|token| match token.bytes().all(|b| b.is_ascii_graphic()) {
            true => Ok(Arc::from(token.into_bytes())),
            false => Err(AuthConfigError::NotVisibleAscii),
        })
        .transpose()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const TOKEN: &str = "s3cret-token-value";

    fn configure(pairs: &[(&str, &str)]) -> Result<Authenticator, AuthConfigError> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Authenticator::from_lookup(|name| Ok(map.get(name).cloned()))
    }

    fn build(pairs: &[(&str, &str)]) -> Authenticator {
        configure(pairs).unwrap()
    }

    fn enforcing() -> Authenticator {
        build(&[(AUTH_TOKEN_VAR, TOKEN)])
    }

    fn opted_out() -> Authenticator {
        build(&[(ALLOW_UNAUTHENTICATED_VAR, "1")])
    }

    #[test]
    fn an_unreadable_variable_is_an_error_naming_it() {
        for var in [AUTH_TOKEN_VAR, ALLOW_UNAUTHENTICATED_VAR] {
            let result = Authenticator::from_lookup(|name| match name == var {
                true => Err(AuthConfigError::NotUtf8(name)),
                false => Ok(None),
            });
            assert_eq!(result.unwrap_err(), AuthConfigError::NotUtf8(var));
        }
        assert_eq!(
            AuthConfigError::NotUtf8(AUTH_TOKEN_VAR).to_string(),
            "DENGJEN_GRPC_AUTH_TOKEN is not valid UTF-8"
        );
    }

    #[test]
    fn a_token_no_client_could_send_is_an_error_not_a_dead_server() {
        for token in ["sëcret", "two words", "tab\tinside", "nul\u{0}"] {
            let result = configure(&[(AUTH_TOKEN_VAR, token)]);
            assert_eq!(
                result.unwrap_err(),
                AuthConfigError::NotVisibleAscii,
                "{token:?}"
            );
        }
    }

    #[test]
    fn a_missing_or_blank_token_refuses_to_start() {
        for pairs in [&[][..], &[(AUTH_TOKEN_VAR, "  \t ")][..]] {
            assert_eq!(
                configure(pairs).unwrap_err(),
                AuthConfigError::MissingToken,
                "{pairs:?}"
            );
        }
    }

    #[test]
    fn the_refusal_names_the_token_and_the_opt_out() {
        let message = AuthConfigError::MissingToken.to_string();
        assert!(message.contains(AUTH_TOKEN_VAR), "{message}");
        assert!(
            message.contains(&format!("{ALLOW_UNAUTHENTICATED_VAR}=1")),
            "{message}"
        );
    }

    #[test]
    fn a_blank_opt_out_counts_as_unset() {
        assert_eq!(
            configure(&[(ALLOW_UNAUTHENTICATED_VAR, " ")]).unwrap_err(),
            AuthConfigError::MissingToken
        );
    }

    #[test]
    fn the_opt_out_accepts_only_1() {
        for value in ["0", "true", "yes", "2", "1 1"] {
            assert_eq!(
                configure(&[(ALLOW_UNAUTHENTICATED_VAR, value)]).unwrap_err(),
                AuthConfigError::InvalidOptOut,
                "{value:?}"
            );
        }
        assert!(AuthConfigError::InvalidOptOut
            .to_string()
            .contains(ALLOW_UNAUTHENTICATED_VAR));
    }

    #[test]
    fn a_token_wins_over_the_opt_out() {
        let auth = build(&[(AUTH_TOKEN_VAR, TOKEN), (ALLOW_UNAUTHENTICATED_VAR, "1")]);
        assert!(auth.is_enforcing());
        assert!(auth.intercept(request_with(None)).is_err());
    }

    #[test]
    fn an_invalid_opt_out_is_an_error_even_with_a_token() {
        let result = configure(&[(AUTH_TOKEN_VAR, TOKEN), (ALLOW_UNAUTHENTICATED_VAR, "true")]);
        assert_eq!(result.err(), Some(AuthConfigError::InvalidOptOut));
    }

    #[test]
    fn startup_errors_print_their_message_not_a_variant_name() {
        let shown = format!("{:?}", AuthConfigError::MissingToken);
        assert_eq!(shown, AuthConfigError::MissingToken.to_string());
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
    fn the_opt_out_lets_every_request_through() {
        let auth = opted_out();
        assert!(!auth.is_enforcing());
        assert!(auth.intercept(request_with(None)).is_ok());
        assert!(auth
            .intercept(request_with(Some("Bearer anything")))
            .is_ok());
    }

    #[test]
    fn a_blank_token_with_the_opt_out_runs_open() {
        let auth = build(&[(AUTH_TOKEN_VAR, "  \t "), (ALLOW_UNAUTHENTICATED_VAR, "1")]);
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
