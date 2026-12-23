//! The loopback redirect listener (RFC 8252 sections 7.3 and 8.3).

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::oauth::{
    constant_time_eq, OAuthError, PendingRedirect, ProviderErrorCode, RedirectConfig,
    RedirectListener,
};

/// The largest request head read from the browser.
const MAX_HEAD: usize = 8 * 1024;

/// How long one connection may take to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// How often the listener looks for a connection and for cancellation.
const POLL: Duration = Duration::from_millis(20);

/// Sent before the code is exchanged and the sign-in stored, which can
/// still fail: it must not say that the account is linked.
const SUCCESS_PAGE: &str = "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Open Record</title></head><body><p>Open Record received the platform's answer. \
Close this tab and return to the app: it shows whether your account is connected.</p></body></html>";

const FAILURE_PAGE: &str = "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Open Record</title></head><body><p>The sign-in could not be completed. \
Return to Open Record and try again.</p></body></html>";

/// [`RedirectListener`] on `127.0.0.1`, never on another interface.
#[derive(Debug, Default, Clone, Copy)]
pub struct LoopbackRedirectListener;

impl RedirectListener for LoopbackRedirectListener {
    fn open(&self, redirect: &RedirectConfig) -> Result<Box<dyn PendingRedirect>, OAuthError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, redirect.port.unwrap_or(0)))
            .map_err(|_| OAuthError::ListenerUnavailable)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| OAuthError::ListenerUnavailable)?;
        let port = listener
            .local_addr()
            .map_err(|_| OAuthError::ListenerUnavailable)?
            .port();
        Ok(Box::new(LoopbackPending {
            listener,
            redirect_uri: format!("http://{}:{port}{}", redirect.host.as_str(), redirect.path),
            path: redirect.path.clone(),
        }))
    }
}

/// A bound listener waiting for the callback.
struct LoopbackPending {
    listener: TcpListener,
    redirect_uri: String,
    path: String,
}

impl fmt::Debug for LoopbackPending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoopbackPending")
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl PendingRedirect for LoopbackPending {
    fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    fn wait(
        &mut self,
        expected_state: &Secret,
        timeout: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<Secret, OAuthError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err(OAuthError::Cancelled);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(OAuthError::TimedOut);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let budget = READ_TIMEOUT.min(deadline - now).max(POLL);
                    let limits = Limits {
                        until: now + budget,
                        cancel,
                    };
                    if let Some(outcome) = self.answer(stream, expected_state, limits) {
                        return outcome;
                    }
                }
                // WouldBlock, or a connection reset before it was taken.
                Err(_) => thread::sleep(POLL),
            }
        }
    }
}

/// When to give up on one connection, however its bytes come.
#[derive(Clone, Copy)]
struct Limits<'a> {
    /// The whole head has come by then.
    until: Instant,
    cancel: Option<&'a CancellationToken>,
}

/// What one request asked for.
enum Request {
    /// Not a callback: answered and ignored.
    Ignored,
    /// The callback's query.
    Callback(Secret),
}

impl LoopbackPending {
    /// Answer one connection; `Some` when it was the callback.
    fn answer(
        &self,
        mut stream: TcpStream,
        expected_state: &Secret,
        limits: Limits<'_>,
    ) -> Option<Result<Secret, OAuthError>> {
        let request = self.read_request(&mut stream, limits);
        let Request::Callback(query) = request else {
            return None;
        };
        let outcome = check_callback(query.expose(), expected_state);
        let (status, page) = if outcome.is_ok() {
            ("200 OK", SUCCESS_PAGE)
        } else {
            ("400 Bad Request", FAILURE_PAGE)
        };
        respond(&mut stream, status, page);
        Some(outcome)
    }

    /// Read the request head and classify it, answering what is not the
    /// callback.
    fn read_request(&self, stream: &mut TcpStream, limits: Limits<'_>) -> Request {
        if stream.set_nonblocking(false).is_err()
            || stream.set_read_timeout(Some(POLL)).is_err()
            || stream.set_write_timeout(Some(READ_TIMEOUT)).is_err()
        {
            return Request::Ignored;
        }
        let Some(head) = read_head(stream, limits) else {
            respond(stream, "400 Bad Request", FAILURE_PAGE);
            return Request::Ignored;
        };
        let line = head.expose().split("\r\n").next().unwrap_or("");
        let mut parts = line.split(' ');
        let (Some(method), Some(target), Some(version), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            respond(stream, "400 Bad Request", FAILURE_PAGE);
            return Request::Ignored;
        };
        if !version.starts_with("HTTP/1.") {
            respond(stream, "400 Bad Request", FAILURE_PAGE);
            return Request::Ignored;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != self.path {
            respond(stream, "404 Not Found", FAILURE_PAGE);
            return Request::Ignored;
        }
        if method != "GET" {
            respond(stream, "405 Method Not Allowed", FAILURE_PAGE);
            return Request::Ignored;
        }
        Request::Callback(Secret::new(query))
    }
}

/// Read up to the blank line ending the head; `None` when the head is
/// too large, not UTF-8, or does not arrive in time, and once the sign-in
/// is cancelled. A read waits [`POLL`] at most, so both are seen whether
/// the client is silent or sends a byte now and then.
fn read_head(stream: &mut TcpStream, limits: Limits<'_>) -> Option<Secret> {
    let mut head = Vec::with_capacity(1024);
    let mut buffer = [0u8; 1024];
    let complete = loop {
        if Instant::now() >= limits.until
            || limits.cancel.is_some_and(CancellationToken::is_cancelled)
        {
            break false;
        }
        match stream.read(&mut buffer) {
            Ok(0) => break false,
            Ok(n) => {
                head.extend_from_slice(&buffer[..n]);
                if head.windows(4).any(|w| w == b"\r\n\r\n") {
                    break true;
                }
                if head.len() > MAX_HEAD {
                    break false;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut
                ) => {}
            Err(_) => break false,
        }
    };
    buffer.fill(0);
    let text = if complete {
        String::from_utf8(head).ok()
    } else {
        head.fill(0);
        None
    };
    text.map(Secret::new)
}

/// Check the callback's query against the expected state.
pub(super) fn check_callback(query: &str, expected_state: &Secret) -> Result<Secret, OAuthError> {
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match name {
            "code" => &mut code,
            "state" => &mut state,
            "error" => &mut error,
            _ => continue,
        };
        // RFC 6749 section 3.1: a parameter is never sent twice.
        if slot.is_some() {
            return Err(OAuthError::StateMismatch);
        }
        *slot = Some(Secret::new(
            percent_decode(value).ok_or(OAuthError::StateMismatch)?,
        ));
    }
    // The state is checked first: nothing else of a reply that is not
    // ours is trusted, not even its error.
    let Some(state) = state else {
        return Err(OAuthError::StateMismatch);
    };
    if !constant_time_eq(
        state.expose().as_bytes(),
        expected_state.expose().as_bytes(),
    ) {
        return Err(OAuthError::StateMismatch);
    }
    if let Some(error) = error {
        return Err(OAuthError::AuthorizationRefused(
            ProviderErrorCode::from_code(error.expose()),
        ));
    }
    match code {
        Some(code) if !code.is_empty() => Ok(code),
        _ => Err(OAuthError::MissingCode),
    }
}

/// Decode `%XX` escapes and `+` (form encoding); `None` for a broken
/// escape or a result that is not UTF-8.
pub(super) fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = value.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Send a fixed page; nothing from the request is reflected.
fn respond(stream: &mut TcpStream, status: &str, page: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'\r\n\
         Connection: close\r\n\r\n",
        page.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(page.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Secret {
        Secret::new("expected-state")
    }

    #[test]
    fn the_callback_gives_its_code_when_the_state_matches() {
        let code = check_callback("code=abc%2Fd+e&state=expected-state&x=1", &state()).unwrap();
        assert_eq!(code.expose(), "abc/d e");
    }

    #[test]
    fn a_callback_with_another_missing_or_doubled_state_is_refused() {
        for query in [
            "code=abc&state=other",
            "code=abc",
            "code=abc&state=expected-state&state=expected-state",
            "code=abc&code=def&state=expected-state",
            "code=abc&state=expected-stat",
            "code=abc&state=%ZZ",
            "error=access_denied",
            "error=access_denied&state=other",
        ] {
            assert_eq!(
                check_callback(query, &state()).unwrap_err(),
                OAuthError::StateMismatch,
                "{query}"
            );
        }
    }

    #[test]
    fn an_error_with_our_state_is_a_refusal_and_a_missing_code_is_reported() {
        assert_eq!(
            check_callback("error=access_denied&state=expected-state", &state()).unwrap_err(),
            OAuthError::AuthorizationRefused(ProviderErrorCode::AccessDenied)
        );
        assert_eq!(
            check_callback("error=whatever%3Cb%3E&state=expected-state", &state()).unwrap_err(),
            OAuthError::AuthorizationRefused(ProviderErrorCode::Other)
        );
        assert_eq!(
            check_callback("state=expected-state", &state()).unwrap_err(),
            OAuthError::MissingCode
        );
        assert_eq!(
            check_callback("code=&state=expected-state", &state()).unwrap_err(),
            OAuthError::MissingCode
        );
    }

    #[test]
    fn escapes_are_decoded_or_refused() {
        assert_eq!(percent_decode("a%20b+c").as_deref(), Some("a b c"));
        assert_eq!(percent_decode("%C3%A9").as_deref(), Some("é"));
        assert_eq!(percent_decode("%"), None);
        assert_eq!(percent_decode("%4"), None);
        assert_eq!(percent_decode("%FF"), None);
    }
}
