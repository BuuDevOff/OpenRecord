//! The two HTTP requests of WHIP, over the crate's own TCP and TLS link:
//! they stop at once on an abort, and trust what RTMPS trusts.
//!
//! One request per connection (`Connection: close`), HTTP/1.1, and an
//! answer read whole within fixed bounds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{AbortSignal, PublishError, StreamFailure};
use rustls::ClientConfig;

use super::address::WhipAddress;
use crate::link::Link;

/// Most bytes of status line and headers read.
const MAX_HEAD: usize = 64 * 1024;
/// Most bytes of body read: a session description takes a few thousand.
const MAX_BODY: usize = 256 * 1024;

const USER_AGENT: &str = concat!("OpenRecord/", env!("CARGO_PKG_VERSION"));

/// Bytes that held a secret: overwritten when dropped, with the caveats
/// of [`Secret`].
struct Wipe(Vec<u8>);

impl Drop for Wipe {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// An answer.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Response {
    pub status: u16,
    /// The `Location` header.
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// How to reach servers.
pub(super) struct Http<'a> {
    pub tls: Option<Arc<ClientConfig>>,
    pub connect_timeout: Duration,
    pub deadline: Instant,
    pub abort: &'a AbortSignal,
}

impl Http<'_> {
    /// Send `method` to `address` with the bearer `token`, and `sdp` as
    /// the body when there is one; read the answer.
    pub(super) fn request(
        &self,
        method: &str,
        address: &WhipAddress,
        token: Option<&Secret>,
        sdp: Option<&str>,
    ) -> Result<Response, PublishError> {
        let tls = if address.tls { self.tls.clone() } else { None };
        if address.tls && tls.is_none() {
            return Err(PublishError::fatal(StreamFailure::Internal));
        }
        let mut link = Link::open_host(
            &address.host,
            address.port,
            tls,
            self.connect_timeout,
            self.abort,
            self.deadline,
        )?;
        // Holds the token: overwritten when dropped.
        let mut request = Wipe(Vec::with_capacity(4096));
        head(&mut request.0, method, address, token, sdp.map(str::len));
        request.0.extend_from_slice(sdp.unwrap_or("").as_bytes());
        link.write_all(&request.0)?;
        read_response(&mut |out| link.read_more(out, self.deadline))
    }
}

/// The request line and the headers.
fn head(
    out: &mut Vec<u8>,
    method: &str,
    address: &WhipAddress,
    token: Option<&Secret>,
    body: Option<usize>,
) {
    let mut line = |parts: &[&str]| {
        for part in parts {
            out.extend_from_slice(part.as_bytes());
        }
        out.extend_from_slice(b"\r\n");
    };
    line(&[method, " ", &address.path, " HTTP/1.1"]);
    line(&["Host: ", &address.authority]);
    line(&["User-Agent: ", USER_AGENT]);
    line(&["Connection: close"]);
    if let Some(token) = token {
        line(&["Authorization: Bearer ", token.expose()]);
    }
    if let Some(length) = body {
        line(&["Content-Type: application/sdp"]);
        line(&["Accept: application/sdp"]);
        line(&["Content-Length: ", &length.to_string()]);
    }
    line(&[]);
}

fn broken<E>(_: E) -> PublishError {
    PublishError::retryable(StreamFailure::Protocol)
}

/// Read an answer; `more` appends at least a byte, or fails with
/// [`StreamFailure::ConnectionLost`] at the end of the connection.
fn read_response(
    more: &mut dyn FnMut(&mut Vec<u8>) -> Result<(), PublishError>,
) -> Result<Response, PublishError> {
    let mut data = Vec::new();
    loop {
        let end = loop {
            if let Some(end) = data.windows(4).position(|four| four == b"\r\n\r\n") {
                break end;
            }
            if data.len() > MAX_HEAD {
                return Err(broken(()));
            }
            more(&mut data)?;
        };
        let head = Head::parse(&data[..end])?;
        data.drain(..end + 4);
        // An interim answer precedes the real one (RFC 9110, 15.2).
        if (100..200).contains(&head.status) {
            continue;
        }
        let body = if matches!(head.status, 204 | 304) {
            Vec::new()
        } else {
            read_body(&head, data, more)?
        };
        return Ok(Response {
            status: head.status,
            location: head.location,
            body,
        });
    }
}

/// What matters of the status line and the headers.
struct Head {
    status: u16,
    location: Option<String>,
    length: Option<usize>,
    chunked: bool,
}

impl Head {
    fn parse(head: &[u8]) -> Result<Self, PublishError> {
        let head = std::str::from_utf8(head).map_err(broken)?;
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or_default();
        let mut words = status_line.split(' ');
        if !words
            .next()
            .is_some_and(|version| version.starts_with("HTTP/1."))
        {
            return Err(broken(()));
        }
        let mut parsed = Self {
            status: words
                .next()
                .filter(|status| status.len() == 3)
                .and_then(|status| status.parse().ok())
                .ok_or_else(|| broken(()))?,
            location: None,
            length: None,
            chunked: false,
        };
        for line in lines {
            let (name, value) = line.split_once(':').ok_or_else(|| broken(()))?;
            let value = value.trim();
            if name.eq_ignore_ascii_case("location") {
                parsed.location = Some(value.to_owned());
            } else if name.eq_ignore_ascii_case("content-length") {
                parsed.length = Some(value.parse().map_err(broken)?);
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                parsed.chunked = value.eq_ignore_ascii_case("chunked");
                if !parsed.chunked {
                    return Err(broken(()));
                }
            }
        }
        Ok(parsed)
    }
}

/// The body, of which `data` already arrived (RFC 9112, section 6.3).
fn read_body(
    head: &Head,
    mut data: Vec<u8>,
    more: &mut dyn FnMut(&mut Vec<u8>) -> Result<(), PublishError>,
) -> Result<Vec<u8>, PublishError> {
    let checked = |data: &Vec<u8>| {
        if data.len() > MAX_BODY {
            Err(broken(()))
        } else {
            Ok(())
        }
    };
    if head.chunked {
        loop {
            checked(&data)?;
            if let Some(body) = unchunked(&data)? {
                return Ok(body);
            }
            more(&mut data)?;
        }
    }
    if let Some(length) = head.length {
        if length > MAX_BODY {
            return Err(broken(()));
        }
        while data.len() < length {
            more(&mut data)?;
        }
        data.truncate(length);
        return Ok(data);
    }
    // Neither: the body ends with the connection.
    loop {
        checked(&data)?;
        match more(&mut data) {
            Ok(()) => {}
            Err(error)
                if error.failure == StreamFailure::ConnectionLost && error.is_retryable() =>
            {
                return Ok(data)
            }
            Err(error) => return Err(error),
        }
    }
}

/// The body in chunks `data` holds, or `None` until all of it arrived.
fn unchunked(data: &[u8]) -> Result<Option<Vec<u8>>, PublishError> {
    let mut body = Vec::new();
    let mut rest = data;
    loop {
        let Some(line) = rest.windows(2).position(|two| two == b"\r\n") else {
            return Ok(None);
        };
        let size = std::str::from_utf8(&rest[..line]).map_err(broken)?;
        let size = size.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size, 16).map_err(broken)?;
        if size > MAX_BODY {
            return Err(broken(()));
        }
        rest = &rest[line + 2..];
        if size == 0 {
            // Trailers, if any, say nothing needed here.
            return Ok(Some(body));
        }
        let Some((chunk, after)) = rest.split_at_checked(size) else {
            return Ok(None);
        };
        body.extend_from_slice(chunk);
        match after.split_at_checked(2) {
            Some((b"\r\n", after)) => rest = after,
            Some(_) => return Err(broken(())),
            None => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read an answer that arrives `step` bytes at a time.
    fn read(answer: &[u8], step: usize) -> Result<Response, PublishError> {
        let mut pieces = answer.chunks(step);
        read_response(&mut |out| {
            let piece = pieces
                .next()
                .ok_or(PublishError::retryable(StreamFailure::ConnectionLost))?;
            out.extend_from_slice(piece);
            Ok(())
        })
    }

    #[test]
    fn answers_are_read_however_they_arrive() {
        let created: &[u8] =
            b"HTTP/1.1 201 Created\r\nLocation: /s/1\r\ncontent-length: 5\r\n\r\nv=0\r\n";
        let chunked: &[u8] = b"HTTP/1.1 201 Created\r\nLOCATION:/s/1\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nv=0\r\n2\r\n\r\n\r\n0\r\n\r\n";
        let closed: &[u8] = b"HTTP/1.0 201 Created\r\nLocation: /s/1\r\n\r\nv=0\r\n";
        let interim: &[u8] = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nLocation: /s/1\r\nContent-Length: 5\r\n\r\nv=0\r\n";
        for answer in [created, chunked, closed, interim] {
            for step in [1, 7, answer.len()] {
                let response = read(answer, step).unwrap();
                assert_eq!(
                    response,
                    Response {
                        status: 201,
                        location: Some("/s/1".to_owned()),
                        body: b"v=0\r\n".to_vec(),
                    }
                );
            }
        }
        let gone = read(b"HTTP/1.1 204 No Content\r\n\r\n", 3).unwrap();
        assert_eq!((gone.status, gone.body.len()), (204, 0));
    }

    #[test]
    fn answers_that_break_the_protocol_are_refused() {
        let protocol = PublishError::retryable(StreamFailure::Protocol);
        for answer in [
            b"SSH-2.0-OpenSSH\r\n\r\n".as_slice(),
            b"HTTP/1.1 2x1 Created\r\n\r\n",
            b"HTTP/1.1 201 Created\r\nnot a header\r\n\r\n",
            b"HTTP/1.1 201 Created\r\nContent-Length: -1\r\n\r\n",
            b"HTTP/1.1 201 Created\r\nContent-Length: 99999999\r\n\r\n",
            b"HTTP/1.1 201 Created\r\nTransfer-Encoding: gzip\r\n\r\n",
            b"HTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
            b"HTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nabc",
            b"HTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
        ] {
            assert_eq!(read(answer, 64), Err(protocol));
        }
        let endless = vec![b'x'; MAX_HEAD * 2];
        assert_eq!(read(&endless, 4096), Err(protocol));
        // Cut short.
        assert_eq!(
            read(b"HTTP/1.1 201 Created\r\nContent-Length: 9\r\n\r\nv=0", 64),
            Err(PublishError::retryable(StreamFailure::ConnectionLost))
        );
    }

    /// Answers of a hostile or broken server, at random
    /// (`docs/security/fuzzing.md`): read or refused, without a panic or a
    /// hang, the same however they arrive, within the size limits; and the
    /// session address they name never leaves HTTPS, where the token goes.
    #[test]
    fn fuzz_answers_and_the_addresses_they_name() {
        use crate::message::fuzz_tests::harness;

        let seeds = [
            b"HTTP/1.1 201 Created\r\nLocation: /s/1\r\nContent-Length: 5\r\n\r\nv=0\r\n".as_slice(),
            b"HTTP/1.1 201 Created\r\nLocation: https://other.example/s?a=b\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nv=0\r\n2\r\n\r\n\r\n0\r\n\r\n",
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.0 201 Created\r\nLocation: //h:1/s\r\n\r\nv=0\r\n",
            b"HTTP/1.1 204 No Content\r\n\r\n",
        ]
        .map(<[u8]>::to_vec)
        .to_vec();
        let address = WhipAddress::parse("https://ingest.example:8443/whip?x=1").unwrap();
        harness::check("whip answer", seeds, 4000, move |answer| {
            let whole = read(answer, answer.len().max(1));
            assert_eq!(read(answer, 3), whole);
            let Ok(response) = whole else { return };
            assert!(response.body.len() <= MAX_BODY);
            if let Some(session) = response.location.and_then(|to| address.join(&to)) {
                assert!(session.tls, "the token would travel in clear");
            }
        });
    }

    /// A server that has an interim answer ready at every read is held to
    /// the deadline as a silent one is.
    #[test]
    fn endless_interim_answers_end_at_the_deadline() {
        use std::io::Write;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let abort = AbortSignal::new();
        let server = std::thread::spawn({
            let abort = abort.clone();
            move || {
                let (mut client, _) = listener.accept().unwrap();
                let many = b"HTTP/1.1 100 Continue\r\n\r\n".repeat(4096);
                let started = Instant::now();
                // Until the client hangs up. One that does not is stopped,
                // so that this fails instead of running for ever.
                while client.write_all(&many).is_ok() {
                    if started.elapsed() > Duration::from_secs(30) {
                        abort.abort();
                    }
                }
            }
        });
        let error = Http {
            tls: None,
            connect_timeout: Duration::from_secs(30),
            deadline: Instant::now() + Duration::from_secs(1),
            abort: &abort,
        }
        .request(
            "POST",
            &WhipAddress::parse(&format!("http://{address}/whip")).unwrap(),
            None,
            Some("v=0"),
        )
        .unwrap_err();
        assert_eq!(error, PublishError::retryable(StreamFailure::TimedOut));
        server.join().unwrap();
    }

    #[test]
    fn a_request_carries_the_token_and_the_offer() {
        let address = WhipAddress::parse("https://ingest.example:8443/whip?x=1").unwrap();
        let mut out = Vec::new();
        head(
            &mut out,
            "POST",
            &address,
            Some(&Secret::new("TOKEN")),
            Some(3),
        );
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("POST /whip?x=1 HTTP/1.1\r\nHost: ingest.example:8443\r\n"));
        assert!(text.contains("\r\nAuthorization: Bearer TOKEN\r\n"));
        assert!(text.contains("\r\nContent-Type: application/sdp\r\n"));
        assert!(text.ends_with("\r\nContent-Length: 3\r\n\r\n"));

        let mut out = Vec::new();
        head(&mut out, "DELETE", &address, None, None);
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("Authorization") && !text.contains("Content-"));
    }
}
