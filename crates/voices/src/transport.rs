//! HTTP downloads: address rules, redirects and time limits (RULE-203, RULE-213).

use crate::error::{VoiceError, VoiceResult};
use crate::idle::IdleTimeout;
use crate::resume::Resuming;
use std::io::Read;
use std::time::Duration;
use ureq::http::{Response as HttpResponse, StatusCode};
use ureq::{Body, BodyReader};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest one connection lives. A body still arriving at that point continues on a new one.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(3600);
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: u32 = 5;

pub struct Response {
    pub status: u16,
    /// The size of the whole file from the `Content-Range` header, when the server states it.
    pub content_range_total: Option<u64>,
    pub body: Box<dyn Read>,
}

pub trait Transport: Send + Sync {
    /// Requests `url`, from byte `range_from` on when it is set. An HTTP error status is a
    /// response, not an error.
    fn get(&self, url: &str, range_from: Option<u64>) -> VoiceResult<Response>;
}

fn bracketed_host(text: &str) -> Option<&str> {
    let (host, after) = text.split_once(']')?;
    (after.is_empty() || after.starts_with(':')).then_some(host)
}

fn host_of(rest: &str) -> Option<&str> {
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|authority| !authority.contains('\\'))?;
    let authority = authority.rsplit('@').next()?;
    match authority.strip_prefix('[') {
        Some(bracketed) => bracketed_host(bracketed),
        None => authority.split(':').next(),
    }
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// `url` without its user information, query and fragment, which can hold credentials. User
/// information that has no `:` and holds an unencoded `/`, `?` or `#` is not recognised: the part
/// before that character stays, and so does the rest after a `/`.
pub(crate) fn redacted(url: &str) -> String {
    let separator = url
        .find("://")
        .filter(|&at| !url[..at].contains(['/', '?', '#', '@']));
    let (scheme, rest) = match separator {
        Some(at) => url.split_at(at + 3),
        None => ("", url),
    };
    if password_holds_a_delimiter(rest) {
        return format!("{scheme}[redacted]");
    }
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = authority.rsplit('@').next().unwrap_or_default();
    format!("{scheme}{host}{path}")
}

/// An unencoded `/`, `?` or `#` in a password ends the authority early, which leaves a `:` or `@`
/// before it and the real `@` after it.
fn password_holds_a_delimiter(rest: &str) -> bool {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    authority.contains([':', '@']) && tail.contains('@')
}

fn redacted_urls(message: &str) -> String {
    message
        .split(' ')
        .map(|word| match word.contains("://") {
            true => redacted(word),
            false => word.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Accepts HTTPS anywhere and plain HTTP only to this machine.
fn check_url(url: &str) -> VoiceResult<()> {
    let allowed = url.starts_with("https://")
        || url
            .strip_prefix("http://")
            .and_then(host_of)
            .is_some_and(is_loopback);
    allowed
        .then_some(())
        .ok_or_else(|| VoiceError::Network(format!("refusing non-HTTPS URL: {}", redacted(url))))
}

/// The first byte and the total size of `bytes <first>-<last>/<total>`, each when it is a number.
#[derive(Debug, Default, PartialEq, Eq)]
struct ContentRange {
    start: Option<u64>,
    total: Option<u64>,
}

fn content_range(value: &str) -> ContentRange {
    let Some(range) = value.trim().strip_prefix("bytes ") else {
        return ContentRange::default();
    };
    ContentRange {
        start: range.split('-').next().and_then(|n| n.trim().parse().ok()),
        total: range.rsplit('/').next().and_then(|n| n.parse().ok()),
    }
}

fn range_of(response: &HttpResponse<Body>) -> ContentRange {
    response
        .headers()
        .get("Content-Range")
        .and_then(|value| value.to_str().ok())
        .map(content_range)
        .unwrap_or_default()
}

fn request(
    agent: &ureq::Agent,
    url: &str,
    range_from: Option<u64>,
) -> Result<HttpResponse<Body>, ureq::Error> {
    let request = agent.get(url).header("Accept-Encoding", "identity");
    match range_from {
        Some(from) => request.header("Range", format!("bytes={from}-")),
        None => request,
    }
    .call()
}

/// The rest of `url` from byte `from`, only when the server answers with exactly that range.
fn rest_of(agent: &ureq::Agent, url: &str, from: u64) -> Option<BodyReader<'static>> {
    let response = request(agent, url, Some(from)).ok()?;
    let continues =
        response.status() == StatusCode::PARTIAL_CONTENT && range_of(&response).start == Some(from);
    continues.then(|| response.into_body().into_reader())
}

pub struct UreqTransport {
    secure: ureq::Agent,
    loopback: ureq::Agent,
    stall: Duration,
}

fn agent(https_only: bool, max_redirects: u32, total: Duration) -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(https_only)
            .http_status_as_error(false)
            .max_redirects(max_redirects)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(total))
            .timeout_recv_body(Some(total))
            .build(),
    )
}

impl UreqTransport {
    pub fn new() -> Self {
        Self::with_stall_timeout(STALL_TIMEOUT)
    }

    /// Fails a body read that waits longer than `stall` for the next bytes.
    pub fn with_stall_timeout(stall: Duration) -> Self {
        Self::with_limits(stall, TOTAL_TIMEOUT)
    }

    fn with_limits(stall: Duration, total: Duration) -> Self {
        Self {
            secure: agent(true, MAX_REDIRECTS, total),
            loopback: agent(false, 0, total),
            stall,
        }
    }

    fn agent_for(&self, url: &str) -> &ureq::Agent {
        if url.starts_with("https://") {
            &self.secure
        } else {
            &self.loopback
        }
    }

    /// The body of `response`, whose first byte is byte `first` of the file. It is `None` for a
    /// status that carries no file content.
    fn body(&self, url: &str, response: HttpResponse<Body>, first: Option<u64>) -> Box<dyn Read> {
        let reader = response.into_body().into_reader();
        let Some(first) = first else {
            return Box::new(IdleTimeout::new(reader, self.stall));
        };
        let (agent, url) = (self.agent_for(url).clone(), url.to_owned());
        let resuming = Resuming::new(reader, first, move |from| rest_of(&agent, &url, from));
        Box::new(IdleTimeout::new(resuming, self.stall))
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for UreqTransport {
    fn get(&self, url: &str, range_from: Option<u64>) -> VoiceResult<Response> {
        check_url(url)?;
        let response = request(self.agent_for(url), url, range_from)
            .map_err(|error| VoiceError::Network(redacted_urls(&error.to_string())))?;
        let status = response.status();
        let first = match status {
            StatusCode::OK => Some(0),
            StatusCode::PARTIAL_CONTENT => range_from,
            _ => None,
        };
        Ok(Response {
            status: status.as_u16(),
            content_range_total: range_of(&response).total,
            body: self.body(url, response, first),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{channel, Receiver};

    #[test]
    fn https_is_allowed_everywhere() {
        assert_eq!(check_url("https://huggingface.co/x/voices.json"), Ok(()));
    }

    #[test]
    fn plain_http_is_allowed_only_for_loopback() {
        for url in [
            "http://127.0.0.1:8080/a",
            "http://localhost/a",
            "http://[::1]:9/a",
        ] {
            assert_eq!(check_url(url), Ok(()), "{url}");
        }
        for url in [
            "http://example.com/a",
            "http://127.0.0.1.evil.com/a",
            "http://127.0.0.1@evil.com/a",
            "http://localhost.evil.com/a",
            "http://[::1]evil.com/",
            "http://[::1",
            "http://evil.com\\@127.0.0.1/",
            "ftp://localhost/a",
            "file:///etc/passwd",
            "",
        ] {
            assert!(
                matches!(check_url(url), Err(VoiceError::Network(_))),
                "{url}"
            );
        }
    }

    #[test]
    fn a_redacted_url_keeps_only_the_scheme_host_and_path() {
        for (url, shown) in [
            (
                "https://u:secret@host:8/a/b?token=secret#f",
                "https://host:8/a/b",
            ),
            ("http://secret@host", "http://host"),
            ("u:secret@host/a?secret", "host/a"),
            ("u:secret@host/a?r=http://x", "host/a"),
            ("https://host/a@b", "https://host/a@b"),
        ] {
            assert_eq!(redacted(url), shown, "{url}");
        }
    }

    #[test]
    fn a_password_holding_a_url_delimiter_is_not_shown() {
        for url in [
            "https://u:pa/ss@host/a",
            "https://u:pa?ss@host/a",
            "https://u:pa#ss@host/a",
            "https://u:p@ss/word@host/a",
            "https://u:12/ss@host/a",
        ] {
            assert_eq!(redacted(url), "https://[redacted]", "{url}");
        }
    }

    #[test]
    fn every_url_in_a_message_is_redacted() {
        assert_eq!(
            redacted_urls("redirect to https://u:secret@cdn/x?sig=secret failed"),
            "redirect to https://cdn/x failed"
        );
        assert_eq!(redacted_urls("io:  timed out"), "io:  timed out");
    }

    #[test]
    fn a_refused_url_is_reported_without_its_credentials() {
        assert_eq!(
            check_url("http://u:secret@example.com/a?token=secret"),
            Err(VoiceError::Network(
                "refusing non-HTTPS URL: http://example.com/a".into()
            ))
        );
    }

    #[test]
    fn content_range_reads_the_start_and_the_total() {
        let range = |start, total| ContentRange { start, total };
        assert_eq!(
            content_range("bytes 100-999/1000"),
            range(Some(100), Some(1000))
        );
        assert_eq!(content_range(" bytes 0-9/10 "), range(Some(0), Some(10)));
        assert_eq!(content_range("bytes 0-9/*"), range(Some(0), None));
        assert_eq!(content_range("bytes */10"), range(None, Some(10)));
        assert_eq!(content_range("items 0-9/10"), ContentRange::default());
        assert_eq!(content_range(""), ContentRange::default());
    }

    const DATA: &[u8] = b"0123456789abcdefghij";

    fn asked_from(stream: &TcpStream) -> usize {
        BufReader::new(stream)
            .lines()
            .map_while(Result::ok)
            .take_while(|line| !line.is_empty())
            .filter_map(|line| {
                let line = line.to_ascii_lowercase();
                line.strip_prefix("range: bytes=")?
                    .strip_suffix('-')?
                    .parse()
                    .ok()
            })
            .last()
            .unwrap_or(0)
    }

    /// Serves one byte every 100 ms. `shift` moves the range that a resumed request gets.
    fn slow_server(shift: usize) -> (String, Receiver<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/voice", listener.local_addr().unwrap());
        let (sender, asked) = channel();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let from = asked_from(&stream);
                let _ = sender.send(from);
                let first = if from == 0 { 0 } else { from + shift };
                std::thread::spawn(move || trickle(&mut stream, first));
            }
        });
        (url, asked)
    }

    fn trickle(stream: &mut TcpStream, first: usize) -> std::io::Result<()> {
        let (status, last, total) = (206, DATA.len() - 1, DATA.len());
        let status = if first == 0 { 200 } else { status };
        write!(
            stream,
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nContent-Range: bytes {first}-{last}/{total}\r\nConnection: close\r\n\r\n",
            total - first
        )?;
        DATA[first..].iter().try_for_each(|byte| {
            stream.write_all(&[*byte])?;
            std::thread::sleep(Duration::from_millis(100));
            Ok(())
        })
    }

    fn short_lived() -> UreqTransport {
        UreqTransport::with_limits(Duration::from_secs(10), Duration::from_millis(700))
    }

    #[test]
    fn rule213_a_body_slower_than_the_overall_limit_arrives_whole_over_new_connections() {
        let (url, asked) = slow_server(0);
        let mut body = short_lived().get(&url, None).unwrap().body;
        let mut bytes = Vec::new();
        body.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, DATA);
        let asked: Vec<usize> = asked.try_iter().collect();
        assert!(asked.len() >= 3, "{asked:?}");
        assert!(asked.is_sorted_by(|a, b| a < b), "{asked:?}");
    }

    #[test]
    fn rule213_a_resumed_download_continues_from_its_own_offset() {
        let (url, asked) = slow_server(0);
        let mut body = short_lived().get(&url, Some(5)).unwrap().body;
        let mut bytes = Vec::new();
        body.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, &DATA[5..]);
        assert_eq!(asked.try_iter().next(), Some(5));
    }

    #[test]
    fn rule213_a_server_that_answers_with_another_range_ends_the_download() {
        let (url, _asked) = slow_server(1);
        let mut body = short_lived().get(&url, None).unwrap().body;
        let mut bytes = Vec::new();
        assert!(body.read_to_end(&mut bytes).is_err());
        assert!(DATA.starts_with(&bytes) && bytes.len() < DATA.len());
    }
}
