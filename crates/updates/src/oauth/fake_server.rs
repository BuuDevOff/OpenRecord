//! An in-process OAuth 2.0 authorization server on the loopback
//! interface, for the tests only. It checks what a real one checks:
//! PKCE `S256` against the challenge (with its own base64url and
//! *ring*'s SHA-256), single-use codes bound to the client and the
//! redirect URI, refresh tokens rotated on use, and revocation.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use ring::digest::{digest, SHA256};

pub(crate) const CLIENT_ID: &str = "fake-client";

/// What the server holds and saw.
#[derive(Default)]
pub(crate) struct State {
    counter: u32,
    /// code -> (challenge, redirect URI, client).
    codes: HashMap<String, (String, String, String)>,
    pub(crate) refresh_tokens: Vec<String>,
    pub(crate) access_tokens: Vec<String>,
    pub(crate) revoked: Vec<(String, String)>,
    /// Every code, token and state the server handed out or received,
    /// for the redaction checks.
    pub(crate) secrets: Vec<String>,
    /// Seconds in `expires_in`.
    pub(crate) lifetime: u64,
    /// When set, the token endpoint answers this status with a body
    /// holding a fresh secret.
    pub(crate) token_status: Option<u16>,
    /// When set, the client must send this secret.
    pub(crate) client_secret: Option<String>,
    /// Requests to the token endpoint, by grant type.
    pub(crate) grants: Vec<String>,
}

pub(crate) struct FakeAuthorizationServer {
    port: u16,
    pub(crate) state: Arc<Mutex<State>>,
}

impl FakeAuthorizationServer {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State {
            lifetime: 3600,
            ..State::default()
        }));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let shared = Arc::clone(&shared);
                thread::spawn(move || serve(stream, &shared));
            }
        });
        Self { port, state }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

/// Base64url without padding, written independently of the app's.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = String::new();
    for byte in bytes {
        bits = (bits << 8) | u32::from(*byte);
        count += 8;
        while count >= 6 {
            count -= 6;
            out.push(char::from(alphabet[((bits >> count) & 63) as usize]));
        }
    }
    if count > 0 {
        out.push(char::from(alphabet[((bits << (6 - count)) & 63) as usize]));
    }
    out
}

pub(crate) fn s256(verifier: &str) -> String {
    base64url(digest(&SHA256, verifier.as_bytes()).as_ref())
}

pub(crate) fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                out.push(u8::from_str_radix(&value[i + 1..i + 3], 16).unwrap());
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
    String::from_utf8(out).unwrap()
}

pub(crate) fn parameters(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name), decode(value))
        })
        .collect()
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let end = line == "\r\n";
        head.push_str(&line);
        if end {
            break;
        }
    }
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let body = String::from_utf8(body).unwrap_or_default();
    let mut words = head.split(' ');
    let method = words.next().unwrap_or("").to_owned();
    let target = words.next().unwrap_or("").to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let (status, extra, reply) = match (method.as_str(), path) {
        ("GET", "/authorize") => authorize(&parameters(query), state),
        ("GET", "/apps") => (
            200,
            String::new(),
            format!("{{\"youtube\":\"{CLIENT_ID}\"}}"),
        ),
        ("GET", "/apps-moved") => (302, "Location: /apps\r\n".to_owned(), String::new()),
        ("POST", "/token") => token(&parameters(&body), state),
        ("POST", "/revoke") => revoke(&parameters(&body), state),
        ("POST", "/moved") => (302, "Location: /token\r\n".to_owned(), String::new()),
        _ => (404, String::new(), String::new()),
    };
    let answer = format!(
        "HTTP/1.1 {status} Fake\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    );
    let stream = reader.get_mut();
    let _ = stream.write_all(answer.as_bytes());
    let _ = stream.flush();
}

/// The user approves at once: a code bound to the challenge, sent back
/// to the redirect URI with the state.
fn authorize(query: &HashMap<String, String>, state: &Mutex<State>) -> (u16, String, String) {
    let get = |name: &str| query.get(name).cloned().unwrap_or_default();
    if get("response_type") != "code"
        || get("client_id") != CLIENT_ID
        || get("code_challenge_method") != "S256"
        || get("code_challenge").len() != 43
    {
        return (400, String::new(), "{\"error\":\"invalid_request\"}".into());
    }
    let mut state_guard = state.lock().unwrap();
    state_guard.counter += 1;
    let code = format!(
        "fake-code-{}-{}",
        state_guard.counter,
        get("code_challenge")
    );
    let redirect = get("redirect_uri");
    state_guard.codes.insert(
        code.clone(),
        (get("code_challenge"), redirect.clone(), get("client_id")),
    );
    state_guard.secrets.push(code.clone());
    state_guard.secrets.push(get("state"));
    let location = format!(
        "Location: {redirect}?code={code}&state={}\r\n",
        encode(&get("state"))
    );
    (302, location, String::new())
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn token(form: &HashMap<String, String>, state: &Mutex<State>) -> (u16, String, String) {
    let mut s = state.lock().unwrap();
    let get = |name: &str| form.get(name).cloned().unwrap_or_default();
    s.grants.push(get("grant_type"));
    if let Some(status) = s.token_status {
        // A body that carries a secret, to show it never reaches an error.
        let leaked = format!("leaked-in-body-{}", s.counter);
        s.secrets.push(leaked.clone());
        return (
            status,
            String::new(),
            format!("{{\"error\":\"invalid_grant\",\"error_description\":\"{leaked}\",\"access_token\":\"{leaked}\"}}"),
        );
    }
    if get("client_id") != CLIENT_ID
        || s.client_secret
            .as_ref()
            .is_some_and(|c| *c != get("client_secret"))
    {
        return (401, String::new(), "{\"error\":\"invalid_client\"}".into());
    }
    let invalid_grant = |echo: &str| {
        (
            400,
            String::new(),
            format!(
                "{{\"error\":\"invalid_grant\",\"error_description\":\"no such grant {echo}\"}}"
            ),
        )
    };
    match get("grant_type").as_str() {
        "authorization_code" => {
            let code = get("code");
            // Single use: taken out whatever follows.
            let Some((challenge, redirect, client)) = s.codes.remove(&code) else {
                return invalid_grant(&code);
            };
            let verifier = get("code_verifier");
            let verifier_ok = (43..=128).contains(&verifier.len())
                && verifier
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
            if !verifier_ok
                || s256(&verifier) != challenge
                || get("redirect_uri") != redirect
                || client != CLIENT_ID
            {
                return invalid_grant(&code);
            }
            s.secrets.push(verifier);
        }
        "refresh_token" => {
            let refresh = get("refresh_token");
            let Some(index) = s.refresh_tokens.iter().position(|t| *t == refresh) else {
                return invalid_grant(&refresh);
            };
            // Rotation: the used token is spent.
            s.refresh_tokens.remove(index);
        }
        _ => {
            return (
                400,
                String::new(),
                "{\"error\":\"unsupported_grant_type\"}".into(),
            )
        }
    }
    s.counter += 1;
    let access = format!("fake-access-{}", s.counter);
    let refresh = format!("fake-refresh-{}", s.counter);
    s.access_tokens.push(access.clone());
    s.refresh_tokens.push(refresh.clone());
    s.secrets.push(access.clone());
    s.secrets.push(refresh.clone());
    let lifetime = s.lifetime;
    (
        200,
        "Cache-Control: no-store\r\n".into(),
        format!(
            "{{\"access_token\":\"{access}\",\"token_type\":\"bearer\",\"expires_in\":{lifetime},\
             \"refresh_token\":\"{refresh}\",\"scope\":[\"channel:manage\",\"chat:read\"]}}"
        ),
    )
}

fn revoke(form: &HashMap<String, String>, state: &Mutex<State>) -> (u16, String, String) {
    let mut s = state.lock().unwrap();
    let get = |name: &str| form.get(name).cloned().unwrap_or_default();
    if get("client_id") != CLIENT_ID {
        return (401, String::new(), "{\"error\":\"invalid_client\"}".into());
    }
    let token = get("token");
    s.refresh_tokens.retain(|t| *t != token);
    s.access_tokens.retain(|t| *t != token);
    s.revoked.push((token, get("token_type_hint")));
    (200, String::new(), String::new())
}
