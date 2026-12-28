//! From a server of these tests on the loopback address: no other computer
//! is reached.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use openrecord_application::ports::muxing::Container;

use super::super::tests::support::{self, PICTURES, SIZE};
use super::*;

/// What the server answers.
#[derive(Clone)]
enum Answer {
    /// The bytes in 40 pieces, one every 25 ms, without saying how long
    /// they are: a live stream.
    Live(Vec<u8>),
    /// Any part of the bytes that is asked for.
    File(Vec<u8>),
    Missing,
    Text,
}

fn answer(mut client: TcpStream, answer: &Answer) {
    let mut request = [0_u8; 8_192];
    let read = client.read(&mut request).unwrap_or(0);
    let request = String::from_utf8_lossy(&request[..read]).to_lowercase();
    let head = |status: &str, rest: &str| {
        format!("HTTP/1.1 {status}\r\nConnection: close\r\n{rest}\r\n").into_bytes()
    };
    match answer {
        Answer::Live(bytes) => {
            let _ = client.write_all(&head("200 OK", ""));
            for piece in bytes.chunks(bytes.len().div_ceil(40)) {
                if client.write_all(piece).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        Answer::File(bytes) => {
            let from = request
                .split("range: bytes=")
                .nth(1)
                .and_then(|rest| rest.split('-').next()?.parse::<usize>().ok());
            let status = if from.is_some() {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let part = &bytes[from.unwrap_or(0)..];
            let rest = format!("Accept-Ranges: bytes\r\nContent-Length: {}\r\n", part.len());
            let _ = client.write_all(&head(status, &rest));
            let _ = client.write_all(part);
        }
        Answer::Missing => {
            let _ = client.write_all(&head("404 Not Found", "Content-Length: 0\r\n"));
        }
        Answer::Text => {
            let _ = client.write_all(&head("200 OK", "Content-Length: 5\r\n"));
            let _ = client.write_all(b"hello");
        }
    }
}

/// A server that gives every request `with`; its address.
fn serve(with: Answer) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in server.incoming().map_while(Result::ok) {
            let with = with.clone();
            std::thread::spawn(move || answer(client, &with));
        }
    });
    format!("http://127.0.0.1:{port}/live?token=secret")
}

fn pictures(address: &str) -> usize {
    let mut stream = HttpVideos::new().open(address).unwrap();
    assert_eq!((stream.info().width, stream.info().height), SIZE);
    let mut last = None;
    let mut count = 0;
    while let Some(picture) = stream.next_picture().unwrap() {
        assert!(last < Some(picture.at_ns), "in order");
        last = Some(picture.at_ns);
        count += 1;
    }
    count
}

#[test]
fn a_live_stream_is_decoded_while_it_is_sent() {
    for container in [Container::FMp4, Container::Mkv] {
        let address = serve(Answer::Live(support::write(container, None)));
        let started = Instant::now();
        assert_eq!(pictures(&address), PICTURES as usize, "{container:?}");
        assert!(
            started.elapsed() >= Duration::from_millis(900),
            "came along"
        );
    }
}

#[test]
fn a_file_with_its_header_at_the_end_is_gone_to() {
    let file = support::write(Container::Mp4, None);
    let place = |name: &[u8]| file.windows(4).position(|kind| kind == name).unwrap();
    assert!(place(b"moov") > place(b"mdat"), "at the end");
    assert_eq!(pictures(&serve(Answer::File(file))), PICTURES as usize);
}

#[test]
fn a_refusal_never_repeats_the_address() {
    let refusal = |address: &str| HttpVideos::new().open(address).err().expect("refused");
    assert_eq!(refusal(&serve(Answer::Missing)), NOT_OPENED);
    assert_eq!(refusal(&serve(Answer::Text)), NOT_READ);
    assert_eq!(refusal("file:///etc/passwd"), NOT_OPENED);
    assert_eq!(refusal("not an address"), NOT_OPENED);
    // Nothing listens there.
    let gone = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    assert_eq!(refusal(&format!("http://{gone}/secret")), NOT_OPENED);
}
