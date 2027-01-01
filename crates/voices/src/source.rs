//! Where a voice list comes from, and what it must prove before anyone reads it (SEC-003,
//! RULE-073).

use crate::catalogue::MAX_CATALOGUE_BYTES;
use crate::error::{VoiceError, VoiceResult};
use crate::layout::PIPER_CATALOGUE_URL;
use crate::signature::TrustedKeys;
use crate::transport::{redacted, Transport};
use std::io::Read;

pub(crate) const MAX_SIGNATURE_BYTES: usize = 16 * 1024;
const SIGNATURE_SUFFIX: &str = ".minisig";
/// Piper's own list, which has only MD5 digests.
const UNSIGNED_PIPER_URLS: [&str; 2] = [
    "https://huggingface.co/rhasspy/piper-voices/raw/main/voices.json",
    "https://huggingface.co/rhasspy/piper-voices/resolve/main/voices.json",
];

/// Separates the signature from the list in a signed cache file. Signature text never holds it.
const SEPARATOR: u8 = 0;

/// A list that may be read.
pub(crate) struct TrustedList {
    pub(crate) list: Vec<u8>,
    /// What the cache stores, for [`Source::open_cached`].
    pub(crate) cached: Vec<u8>,
    /// `None` for a list that needs no signature.
    version: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Signed,
    Unsigned,
}

/// One list address and the keys that the official list must be signed with.
pub(crate) struct Source<'a> {
    kind: Kind,
    /// [`PIPER_CATALOGUE_URL`] for every spelling of the official address.
    pub(crate) url: &'a str,
    keys: &'a TrustedKeys,
}

struct Signed {
    list: Vec<u8>,
    signature: Vec<u8>,
}

/// `text` with every `%XX` replaced by its byte.
fn percent_decoded(text: &str) -> Vec<u8> {
    let mut parts = text.split('%');
    let mut decoded = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let byte = part
            .get(..2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (byte, part.get(2..)) {
            (Some(byte), Some(rest)) => {
                decoded.push(byte);
                decoded.extend_from_slice(rest.as_bytes());
            }
            _ => {
                decoded.push(b'%');
                decoded.extend_from_slice(part.as_bytes());
            }
        }
    }
    decoded
}

/// The names in `path`, with empty, `.` and `..` segments resolved.
fn segments(path: &[u8]) -> Vec<Vec<u8>> {
    path.split(|byte| *byte == b'/')
        .fold(Vec::new(), |mut names, segment| {
            match segment {
                b"" | b"." => {}
                b".." => {
                    names.pop();
                }
                name => names.push(name.to_ascii_lowercase()),
            }
            names
        })
}

fn host_name(host: &str) -> Vec<u8> {
    let mut name = percent_decoded(host).to_ascii_lowercase();
    while name.last() == Some(&b'.') {
        name.pop();
    }
    name
}

/// The host and path of `url`, without the parts that can be written in more than one way. The
/// port is left out, so the official list needs its signature on every port of that host.
fn host_and_path(url: &str) -> (Vec<u8>, Vec<Vec<u8>>) {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host_and_port = authority.rsplit('@').next().unwrap_or_default();
    let host = host_and_port.split(':').next().unwrap_or_default();
    (host_name(host), segments(&percent_decoded(path)))
}

fn same_file(url: &str, known: &str) -> bool {
    host_and_path(url) == host_and_path(known)
}

fn read_capped(body: impl Read, limit: usize) -> VoiceResult<Vec<u8>> {
    let mut bytes = Vec::new();
    body.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| VoiceError::Network(error.to_string()))?;
    Ok(bytes)
}

fn get(transport: &impl Transport, url: &str, limit: usize) -> VoiceResult<Vec<u8>> {
    let response = transport.get(url, None)?;
    match response.status {
        200 => read_capped(response.body, limit),
        status => Err(VoiceError::Network(format!(
            "HTTP {status} for {}",
            redacted(url)
        ))),
    }
}

fn get_list(transport: &impl Transport, url: &str) -> VoiceResult<Vec<u8>> {
    let list = get(transport, url, MAX_CATALOGUE_BYTES)?;
    (list.len() <= MAX_CATALOGUE_BYTES)
        .then_some(list)
        .ok_or_else(|| VoiceError::CatalogueParse("catalogue exceeds the size limit".into()))
}

fn split_cached(bytes: &[u8]) -> Option<Signed> {
    let at = bytes.iter().position(|byte| *byte == SEPARATOR)?;
    Some(Signed {
        signature: bytes.get(..at)?.to_vec(),
        list: bytes.get(at + 1..)?.to_vec(),
    })
}

impl<'a> Source<'a> {
    /// Refuses Piper's own list and names the list that replaces it.
    pub(crate) fn new(url: &'a str, keys: &'a TrustedKeys) -> VoiceResult<Self> {
        if UNSIGNED_PIPER_URLS.iter().any(|old| same_file(url, old)) {
            return Err(VoiceError::CatalogueParse(format!(
                "{} has no SHA-256 digests; use {PIPER_CATALOGUE_URL}",
                redacted(url)
            )));
        }
        let (kind, url) = if same_file(url, PIPER_CATALOGUE_URL) {
            (Kind::Signed, PIPER_CATALOGUE_URL)
        } else {
            (Kind::Unsigned, url)
        };
        Ok(Self { kind, url, keys })
    }

    /// Downloads the list, and checks its signature when this is the official address.
    pub(crate) fn fetch(&self, transport: &impl Transport) -> VoiceResult<TrustedList> {
        match self.kind {
            Kind::Signed => self.fetch_signed(transport),
            Kind::Unsigned => get_list(transport, self.url).map(|list| TrustedList {
                cached: list.clone(),
                list,
                version: None,
            }),
        }
    }

    /// Tries twice: a list published between the two downloads does not match its signature.
    fn fetch_signed(&self, transport: &impl Transport) -> VoiceResult<TrustedList> {
        self.trust(self.download_signed(transport)?)
            .or_else(|_| self.trust(self.download_signed(transport)?))
    }

    fn trust(&self, signed: Signed) -> VoiceResult<TrustedList> {
        let version = self.version(&signed);
        if version.is_none() {
            return Err(self.refusal(&signed));
        }
        Ok(TrustedList {
            cached: [&signed.signature, &[SEPARATOR][..], &signed.list].concat(),
            list: signed.list,
            version,
        })
    }

    fn refusal(&self, signed: &Signed) -> VoiceError {
        let keys = self.keys;
        let is_signed = signed.signature.len() <= MAX_SIGNATURE_BYTES
            && keys
                .trusted_comment(&signed.list, &signed.signature)
                .is_some();
        let reason = if is_signed {
            "is signed without a version"
        } else {
            "has no valid signature"
        };
        VoiceError::CatalogueParse(format!("{} {reason}", redacted(self.url)))
    }

    fn download_signed(&self, transport: &impl Transport) -> VoiceResult<Signed> {
        Ok(Signed {
            list: get_list(transport, self.url)?,
            signature: get(
                transport,
                &format!("{}{SIGNATURE_SUFFIX}", self.url),
                MAX_SIGNATURE_BYTES,
            )?,
        })
    }

    /// `None` when the list is not trusted.
    fn version(&self, signed: &Signed) -> Option<u64> {
        (signed.signature.len() <= MAX_SIGNATURE_BYTES)
            .then(|| self.keys.version(&signed.list, &signed.signature))
            .flatten()
    }

    /// Refuses a signed list that is older than the one in the cache file. A list that needs no
    /// signature has no version, so its cache file is not read.
    pub(crate) fn refuse_older(
        &self,
        fetched: &TrustedList,
        read_cache: impl FnOnce() -> VoiceResult<Option<Vec<u8>>>,
    ) -> VoiceResult<()> {
        if self.kind == Kind::Unsigned {
            return Ok(());
        }
        let held = read_cache()?.and_then(|cached| self.cached_version(&cached));
        if fetched.version < held {
            return Err(VoiceError::OlderCatalogue(redacted(self.url)));
        }
        Ok(())
    }

    fn cached_version(&self, cached: &[u8]) -> Option<u64> {
        let version = split_cached(cached).and_then(|signed| self.version(&signed));
        if version.is_none() {
            log::warn!(
                "the cached copy of {} is not validly signed, so any version may replace it",
                redacted(self.url)
            );
        }
        version
    }

    /// The list in a cache file. A signed list that no longer verifies counts as not cached.
    pub(crate) fn open_cached(&self, cached: Vec<u8>) -> VoiceResult<Vec<u8>> {
        match self.kind {
            Kind::Unsigned => Ok(cached),
            Kind::Signed => split_cached(&cached)
                .filter(|signed| self.version(signed).is_some())
                .map(|signed| signed.list)
                .ok_or(VoiceError::NoCatalogue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Response;

    struct Missing;

    impl Transport for Missing {
        fn get(&self, _: &str, _: Option<u64>) -> VoiceResult<Response> {
            Ok(Response {
                status: 404,
                content_range_total: None,
                body: Box::new(std::io::empty()),
            })
        }
    }

    #[test]
    fn a_failed_list_download_is_reported_without_the_url_credentials() {
        let keys = TrustedKeys::shipped();
        let source = Source::new("https://u:secret@host/v.json?t=secret", &keys).unwrap();
        assert_eq!(
            source.fetch(&Missing).map(|list| list.list),
            Err(VoiceError::Network(
                "HTTP 404 for https://host/v.json".into()
            ))
        );
    }
}
