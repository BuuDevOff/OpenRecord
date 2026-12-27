//! The provider metadata adapter end to end against an HTTP server on
//! the loopback interface: what reaches the server, byte for byte, and
//! how its replies are read. No real platform is contacted.
//!
//! The exchange here speaks plain HTTP/1.1 to `127.0.0.1` only; it is
//! test code, as the crate ships no exchange.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use openrecord_application::ports::destinations::metadata::{MetadataError, ProviderMetadata};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_streaming::provider_metadata::{
    ApiBases, ExchangeFailed, HttpExchange, HttpProviderMetadata, HttpReply, MetadataRequest,
    ProviderSession, ProviderSessions,
};

/// One request as the server read it.
#[derive(Debug, Clone)]
struct Received {
    request_line: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Received {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// A loopback server answering each request with the next scripted
/// reply, and keeping what it received.
struct Server {
    port: u16,
    received: Arc<Mutex<Vec<Received>>>,
}

impl Server {
    fn start(replies: Vec<(u16, &'static str)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&received);
        thread::spawn(move || {
            for (reply, stream) in replies.into_iter().zip(listener.incoming()) {
                let Ok(stream) = stream else { return };
                serve(stream, reply, &seen);
            }
        });
        Self { port, received }
    }

    fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }
}

fn serve(stream: TcpStream, (status, body): (u16, &str), seen: &Mutex<Vec<Received>>) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.trim_end().split_once(':').unwrap();
        headers.push((name.to_owned(), value.trim().to_owned()));
    }
    let length: usize = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, value)| value.parse().unwrap());
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).unwrap();
    seen.lock().unwrap().push(Received {
        request_line: request_line.trim_end().to_owned(),
        headers,
        body: String::from_utf8(bytes).unwrap(),
    });
    let answer = format!(
        "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    reader.get_mut().write_all(answer.as_bytes()).unwrap();
}

/// Plain HTTP/1.1 to the loopback interface; anything else is refused.
struct LoopbackExchange;

impl HttpExchange for LoopbackExchange {
    fn send(&self, request: &MetadataRequest, token: &Secret) -> Result<HttpReply, ExchangeFailed> {
        let rest = request
            .url
            .strip_prefix("http://127.0.0.1:")
            .ok_or(ExchangeFailed)?;
        let (port, target) = rest.split_at(rest.find('/').ok_or(ExchangeFailed)?);
        let mut stream = TcpStream::connect((
            "127.0.0.1",
            port.parse::<u16>().map_err(|_| ExchangeFailed)?,
        ))
        .map_err(|_| ExchangeFailed)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|_| ExchangeFailed)?;
        let body = request.body.as_deref().unwrap_or("");
        let mut head = format!(
            "{} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\n",
            request.method.as_str(),
            token.expose()
        );
        for (name, value) in &request.headers {
            let _ = write!(head, "{name}: {value}\r\n");
        }
        let _ = write!(head, "Content-Length: {}\r\n\r\n", body.len());
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(body.as_bytes()))
            .map_err(|_| ExchangeFailed)?;
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).map_err(|_| ExchangeFailed)?;
        let text = String::from_utf8(reply).map_err(|_| ExchangeFailed)?;
        let (head, body) = text.split_once("\r\n\r\n").ok_or(ExchangeFailed)?;
        let status = head
            .split(' ')
            .nth(1)
            .and_then(|code| code.parse().ok())
            .ok_or(ExchangeFailed)?;
        Ok(HttpReply {
            status,
            body: body.as_bytes().to_vec(),
        })
    }
}

struct Sessions;

impl ProviderSessions for Sessions {
    fn session(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
    ) -> Result<ProviderSession, MetadataError> {
        // Destination 3 is signed in as the app does it: the platform is
        // asked what to change.
        let known = match destination.get() {
            1 => true,
            3 => false,
            _ => return Err(MetadataError::NotSignedIn),
        };
        Ok(ProviderSession {
            access_token: Secret::new("loopback-token"),
            client_id: Some("loopbackclient".into()),
            target: known.then(|| {
                if platform.as_str() == "youtube" {
                    "vid_42".into()
                } else {
                    "141981764".into()
                }
            }),
        })
    }
}

fn adapter(server: &Server) -> HttpProviderMetadata {
    HttpProviderMetadata::new(
        Arc::new(Sessions),
        Arc::new(LoopbackExchange),
        ApiBases::all_at(&server.base()),
    )
}

fn metadata(title: &str, category: &str) -> StreamMetadata {
    StreamMetadata::new(title, category).unwrap()
}

const SIGNED_IN: DestinationId = DestinationId::from_raw(1);

#[test]
fn twitch_gets_one_patch_with_its_headers_and_the_escaped_title() {
    let server = Server::start(vec![(204, "")]);
    let result = adapter(&server).apply(
        SIGNED_IN,
        &PlatformId::new("twitch"),
        &metadata("Speedrun \"any%\" \\ 配信", "509658"),
    );
    assert_eq!(result, Ok(()));
    let received = server.received();
    assert_eq!(received.len(), 1);
    let request = &received[0];
    assert_eq!(
        request.request_line,
        "PATCH /helix/channels?broadcaster_id=141981764 HTTP/1.1"
    );
    assert_eq!(
        request.header("Authorization"),
        Some("Bearer loopback-token")
    );
    assert_eq!(request.header("Client-Id"), Some("loopbackclient"));
    assert_eq!(request.header("Content-Type"), Some("application/json"));
    assert_eq!(
        request.body,
        "{\"title\":\"Speedrun \\\"any%\\\" \\\\ 配信\",\"game_id\":\"509658\"}"
    );
}

#[test]
fn kick_gets_its_numeric_category() {
    let server = Server::start(vec![(204, "")]);
    let result =
        adapter(&server).apply(SIGNED_IN, &PlatformId::new("kick"), &metadata("Late", "15"));
    assert_eq!(result, Ok(()));
    let request = &server.received()[0];
    assert_eq!(request.request_line, "PATCH /public/v1/channels HTTP/1.1");
    assert_eq!(
        request.header("Authorization"),
        Some("Bearer loopback-token")
    );
    assert_eq!(
        request.body,
        "{\"stream_title\":\"Late\",\"category_id\":15}"
    );
}

#[test]
fn youtube_reads_then_writes_back_what_the_user_wrote_there() {
    let server = Server::start(vec![
        (
            200,
            r#"{"items":[{"id":"vid_42","snippet":{"title":"Old","categoryId":"22","description":"Links \u00e9","tags":["one","two"],"defaultAudioLanguage":"fr","channelTitle":"Nova"}}]}"#,
        ),
        (200, r#"{"id":"vid_42"}"#),
    ]);
    let result = adapter(&server).apply(
        SIGNED_IN,
        &PlatformId::new("youtube"),
        &metadata("New title", "20"),
    );
    assert_eq!(result, Ok(()));
    let received = server.received();
    assert_eq!(received.len(), 2);
    assert_eq!(
        received[0].request_line,
        "GET /youtube/v3/videos?part=snippet&id=vid_42 HTTP/1.1"
    );
    assert_eq!(received[0].body, "");
    assert_eq!(
        received[1].request_line,
        "PUT /youtube/v3/videos?part=snippet HTTP/1.1"
    );
    assert_eq!(
        received[1].header("Authorization"),
        Some("Bearer loopback-token")
    );
    assert_eq!(
        received[1].body,
        "{\"id\":\"vid_42\",\"snippet\":{\"title\":\"New title\",\"categoryId\":\"20\",\"description\":\"Links é\",\"tags\":[\"one\",\"two\"],\"defaultAudioLanguage\":\"fr\"}}"
    );
}

const ASKING: DestinationId = DestinationId::from_raw(3);

#[test]
fn twitch_is_asked_who_is_signed_in_before_the_title_is_set() {
    let server = Server::start(vec![
        (200, r#"{"data":[{"id":"8675309","login":"nova"}]}"#),
        (204, ""),
    ]);
    let result = adapter(&server).apply(ASKING, &PlatformId::new("twitch"), &metadata("Late", ""));
    assert_eq!(result, Ok(()));
    let received = server.received();
    assert_eq!(received[0].request_line, "GET /helix/users HTTP/1.1");
    assert_eq!(received[0].header("Client-Id"), Some("loopbackclient"));
    assert_eq!(
        received[1].request_line,
        "PATCH /helix/channels?broadcaster_id=8675309 HTTP/1.1"
    );
    // An answer that names nobody sends no title.
    let server = Server::start(vec![(200, r#"{"data":[]}"#)]);
    let result = adapter(&server).apply(ASKING, &PlatformId::new("twitch"), &metadata("Late", ""));
    assert_eq!(result, Err(MetadataError::Unreachable));
    assert_eq!(server.received().len(), 1);
}

#[test]
fn youtubes_title_goes_to_the_broadcast_live_or_the_only_one_waiting() {
    let server = Server::start(vec![
        (200, r#"{"items":[]}"#),
        (200, r#"{"items":[{"id":"next_7"}]}"#),
        (
            200,
            r#"{"items":[{"id":"next_7","snippet":{"title":"Old","categoryId":"22"}}]}"#,
        ),
        (200, "{}"),
    ]);
    let youtube = PlatformId::new("youtube");
    let result = adapter(&server).apply(ASKING, &youtube, &metadata("New", "20"));
    assert_eq!(result, Ok(()));
    let lines: Vec<String> = server
        .received()
        .iter()
        .map(|request| request.request_line.clone())
        .collect();
    let list = "GET /youtube/v3/liveBroadcasts?part=id,contentDetails&broadcastType=all&maxResults=50&broadcastStatus";
    assert_eq!(
        lines,
        [
            format!("{list}=active HTTP/1.1"),
            format!("{list}=upcoming HTTP/1.1"),
            "GET /youtube/v3/videos?part=snippet&id=next_7 HTTP/1.1".to_owned(),
            "PUT /youtube/v3/videos?part=snippet HTTP/1.1".to_owned(),
        ]
    );
    // None at all, or several scheduled: no video is read or changed.
    for waiting in [
        r#"{"items":[]}"#,
        r#"{"items":[{"id":"next_7"},{"id":"next_8"}]}"#,
    ] {
        let server = Server::start(vec![(200, r#"{"items":[]}"#), (200, waiting)]);
        let result = adapter(&server).apply(ASKING, &youtube, &metadata("New", "20"));
        assert_eq!(result, Err(MetadataError::NoBroadcast), "{waiting}");
        assert_eq!(server.received().len(), 2, "{waiting}");
    }
}

#[test]
fn xs_title_goes_to_the_live_broadcast() {
    let server = Server::start(vec![
        (
            200,
            r#"{"data":[{"id":"1Old","state":"ENDED"},{"id":"1AbCdEf","state":"RUNNING"}],"meta":{"result_count":2}}"#,
        ),
        (200, r#"{"data":{"id":"1AbCdEf","title":"New"}}"#),
    ]);
    let x = PlatformId::new("x");
    let result = adapter(&server).apply(ASKING, &x, &metadata("New", "gaming"));
    assert_eq!(result, Ok(()));
    let received = server.received();
    assert_eq!(
        received[0].request_line,
        "GET /2/broadcasts?broadcast.fields=id,state&max_results=100 HTTP/1.1"
    );
    assert_eq!(
        received[1].request_line,
        "PUT /2/broadcasts/1AbCdEf HTTP/1.1"
    );
    assert_eq!(
        received[1].header("Authorization"),
        Some("Bearer loopback-token")
    );
    assert_eq!(
        received[1].body,
        r#"{"title":"New","live_category_id":"gaming"}"#
    );
    // Nothing open: nothing is changed.
    let server = Server::start(vec![(200, r#"{"meta":{"result_count":0}}"#)]);
    let result = adapter(&server).apply(ASKING, &x, &metadata("New", ""));
    assert_eq!(result, Err(MetadataError::NoBroadcast));
    assert_eq!(server.received().len(), 1);
}

#[test]
fn the_servers_refusals_come_back_as_fixed_errors() {
    for (status, error) in [
        (401, MetadataError::SignInExpired),
        (403, MetadataError::NotAllowed),
        (400, MetadataError::Refused),
        (429, MetadataError::RateLimited),
        (503, MetadataError::Unreachable),
    ] {
        let server = Server::start(vec![(status, "{\"message\":\"server text\"}")]);
        let result =
            adapter(&server).apply(SIGNED_IN, &PlatformId::new("twitch"), &metadata("x", ""));
        assert_eq!(result, Err(error), "{status}");
        assert!(!error.to_string().contains("server text"));
    }
}

#[test]
fn nothing_is_sent_without_a_sign_in_or_to_a_platform_without_an_api() {
    let server = Server::start(Vec::new());
    let port = adapter(&server);
    assert_eq!(
        port.apply(
            DestinationId::from_raw(2),
            &PlatformId::new("twitch"),
            &metadata("x", "")
        ),
        Err(MetadataError::NotSignedIn)
    );
    assert_eq!(
        port.apply(SIGNED_IN, &PlatformId::new("tiktok"), &metadata("x", "")),
        Err(MetadataError::NoApi)
    );
    assert!(server.received().is_empty());
}
