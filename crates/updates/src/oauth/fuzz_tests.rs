//! Malformed and randomized input to the platform sign-in
//! (`docs/security/fuzzing.md`): the request the loopback listener
//! reads from any local process, the callback's query, and the token
//! endpoint's answers.
//!
//! The seeds are a browser's callback request, queries with escapes,
//! an error and a doubled state, and token answers in the shapes the
//! platforms send. Each case must be answered, read or refused without
//! a panic or a hang.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::thread;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::oauth::{RedirectConfig, RedirectHost, RedirectListener};

use crate::fuzz_tests::{harness, json};

use super::listener::{check_callback, percent_decode};
use super::transport::{parse_grant, rejection};
use super::LoopbackRedirectListener;

const ITERATIONS: usize = 4000;

/// Requests sent to a real listener, one connection each.
const REQUESTS: usize = 150;

const STATE: &str = "s7Kp2-xQ_9";

fn queries() -> Vec<Vec<u8>> {
    [
        "code=abc123&state=s7Kp2-xQ_9",
        "state=s7Kp2-xQ_9&code=a%2Fb%2Bc+d&scope=x%20y",
        "error=access_denied&error_description=No+thanks&state=s7Kp2-xQ_9",
        "code=a&code=b&state=s7Kp2-xQ_9",
    ]
    .iter()
    .map(|query| query.as_bytes().to_vec())
    .collect()
}

#[test]
fn fuzz_callback_queries() {
    let expected = Secret::new(STATE.to_owned());
    assert!(check_callback("code=abc123&state=s7Kp2-xQ_9", &expected).is_ok());
    harness::check("callback query", queries(), ITERATIONS, move |input| {
        let text = String::from_utf8_lossy(input);
        let _ = check_callback(&text, &expected);
        let _ = percent_decode(&text);
    });
}

#[test]
fn fuzz_token_answers() {
    let seeds: Vec<Vec<u8>> = [
        r#"{"access_token":"at-1","refresh_token":"rt-1","token_type":"bearer","expires_in":14400,"scope":["chat:read","channel:read:stream_key"]}"#,
        r#"{"access_token":"at-2","token_type":"Bearer","expires_in":"3599","scope":"https://example.test/auth/youtube"}"#,
        r#"{"error":"invalid_grant","error_description":"expired"}"#,
    ]
    .iter()
    .map(|answer| answer.as_bytes().to_vec())
    .collect();
    json::check("token answer", seeds, ITERATIONS, |input| {
        let body = Secret::new(String::from_utf8_lossy(input).into_owned());
        let _ = parse_grant(&body);
        let _ = rejection(400, &body);
    });
}

/// Connect to `port`, send `request`, close the sending side and read
/// the answer to the end.
fn send(port: u16, request: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(request)?;
    stream.shutdown(Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(answer)
}

#[test]
fn fuzz_requests_to_the_loopback_listener() {
    let seed = b"GET /cb?code=abc123&state=s7Kp2-xQ_9 HTTP/1.1\r\nHost: 127.0.0.1\r\n\
                 User-Agent: browser\r\nAccept: text/html\r\n\r\n"
        .to_vec();
    let mut rng = harness::Rng::new(harness::seed_for("loopback listener"));
    let total = 1 + harness::iterations(REQUESTS);
    let first = seed.clone();
    harness::run(
        "loopback listener",
        total,
        move |case| {
            if case == 0 {
                first.clone()
            } else {
                harness::mutate(&mut rng, &seed)
            }
        },
        |input| {
            let redirect = RedirectConfig {
                host: RedirectHost::Ipv4Loopback,
                port: None,
                path: "/cb".into(),
            };
            let mut pending = LoopbackRedirectListener.open(&redirect).unwrap();
            let port: u16 = pending
                .redirect_uri()
                .rsplit(':')
                .next()
                .and_then(|rest| rest.split('/').next())
                .and_then(|port| port.parse().ok())
                .unwrap();
            // The case's request, then a cancellation, so `wait` returns
            // even when the request is not the callback.
            let request = input.to_vec();
            let (canceller, token) = cancellation_pair();
            let client = thread::spawn(move || {
                let answer = send(port, &request);
                canceller.cancel();
                answer
            });
            let outcome = pending.wait(
                &Secret::new(STATE.to_owned()),
                Duration::from_secs(30),
                Some(&token),
            );
            drop(pending);
            let answer = client.join().unwrap().expect("the listener answers");
            // Every request gets an HTTP answer: 200 or 400 for a
            // callback, 400, 404 or 405 for anything else.
            assert!(
                answer.starts_with(b"HTTP/1.1 "),
                "not an HTTP answer: {} bytes",
                answer.len()
            );
            assert!(
                !matches!(
                    outcome,
                    Err(openrecord_application::ports::oauth::OAuthError::TimedOut)
                ),
                "the listener timed out"
            );
        },
    );
}

#[test]
fn twitchs_own_words_for_an_ended_sign_in_are_understood() {
    use openrecord_application::ports::oauth::{OAuthError, ProviderErrorCode};
    let ended = Secret::new(r#"{"status":400,"message":"Invalid refresh token"}"#);
    assert_eq!(
        rejection(400, &ended),
        OAuthError::Rejected(ProviderErrorCode::InvalidGrant)
    );
    let other = Secret::new(r#"{"status":400,"message":"missing client id"}"#);
    assert_eq!(rejection(400, &other), OAuthError::Server(400));
}
