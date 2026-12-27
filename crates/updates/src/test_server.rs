//! A plain HTTP server on the loopback interface for the tests: it answers
//! each path with a fixed reply and records the requests it received.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

/// What the server answers for one path.
#[derive(Debug, Clone)]
pub(crate) struct Reply {
    path: String,
    status: u16,
    location: Option<String>,
    body: Vec<u8>,
    /// How much of the body is sent before the connection is closed; all
    /// of it, and the connection kept, when `None`.
    sent: Option<usize>,
}

impl Reply {
    pub(crate) fn ok(path: &str, body: &[u8]) -> Self {
        Self {
            path: path.to_owned(),
            status: 200,
            location: None,
            body: body.to_vec(),
            sent: None,
        }
    }

    /// The whole length is announced, and the connection closed after
    /// `sent` bytes.
    pub(crate) fn cut(path: &str, body: &[u8], sent: usize) -> Self {
        Self {
            sent: Some(sent),
            ..Self::ok(path, body)
        }
    }

    pub(crate) fn status(path: &str, status: u16) -> Self {
        Self {
            path: path.to_owned(),
            status,
            location: None,
            body: Vec::new(),
            sent: None,
        }
    }

    /// A `302 Found` to `location`, a path on the same server.
    pub(crate) fn redirect(path: &str, location: &str) -> Self {
        Self {
            path: path.to_owned(),
            status: 302,
            location: Some(location.to_owned()),
            body: Vec::new(),
            sent: None,
        }
    }
}

/// The server. It stops when the test process ends.
pub(crate) struct TestServer {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    pub(crate) fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let replies = replies.clone();
                let seen = Arc::clone(&seen);
                thread::spawn(move || serve(stream, &replies, port, &seen));
            }
        });
        Self { port, requests }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// The head of every request received so far.
    pub(crate) fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn serve(stream: TcpStream, replies: &[Reply], port: u16, seen: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(stream);
    loop {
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
        let path = head.split(' ').nth(1).unwrap_or("").to_owned();
        seen.lock().unwrap().push(head);
        let reply = replies
            .iter()
            .find(|reply| reply.path == path)
            .cloned()
            .unwrap_or_else(|| Reply::status(&path, 404));
        let mut answer = format!(
            "HTTP/1.1 {} Test\r\nContent-Length: {}\r\n",
            reply.status,
            reply.body.len()
        );
        if let Some(location) = &reply.location {
            let _ = write!(answer, "Location: http://127.0.0.1:{port}{location}\r\n");
        }
        answer.push_str("\r\n");
        let stream = reader.get_mut();
        let sent = reply.sent.unwrap_or(reply.body.len());
        if stream.write_all(answer.as_bytes()).is_err()
            || stream.write_all(&reply.body[..sent]).is_err()
            || reply.sent.is_some()
        {
            return;
        }
        // The client may send its next request on the same connection.
        let _ = stream.flush();
    }
}
