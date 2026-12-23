//! Network sources read through Media Foundation (ADR-0304), from a
//! server of this test on the loopback address: no other computer is
//! reached. The clip is one of the workspace's H.264 fixtures, which
//! every Windows with its media features decodes in software; without
//! them the test says it skipped.

#![cfg(target_os = "windows")]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use openrecord_application::ports::network_video::NetworkVideoReader;
use openrecord_application::ports::program::VideoFileReader;
use openrecord_capture::network_video::MediaFoundationNetworkVideos;
use openrecord_capture::video_file::MediaFoundationVideoFiles;

/// Ten pictures of fragmented MP4, as a camera would send them.
const CLIP: &[u8] = include_bytes!("../../../tests/fixtures/nvenc/h264_256x144_10f.mp4");

/// What the server answers.
#[derive(Clone, Copy)]
enum Answer {
    /// The clip in 40 pieces, one every 25 ms, without saying how long it
    /// is: a live stream.
    Live,
    /// No such page.
    Missing,
    /// A text.
    Text,
}

fn answer(mut client: TcpStream, answer: Answer) {
    let mut request = [0_u8; 8_192];
    let _ = client.read(&mut request);
    let head = |status: &str, kind: &str, rest: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nConnection: close\r\n{rest}\r\n")
    };
    match answer {
        Answer::Live => {
            let _ = client.write_all(head("200 OK", "video/mp4", "").as_bytes());
            for piece in CLIP.chunks(CLIP.len().div_ceil(40)) {
                if client.write_all(piece).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        Answer::Missing => {
            let missing = head("404 Not Found", "text/plain", "Content-Length: 0\r\n");
            let _ = client.write_all(missing.as_bytes());
        }
        Answer::Text => {
            let text = "not a video at all";
            let length = format!("Content-Length: {}\r\n", text.len());
            let _ = client.write_all(head("200 OK", "text/plain", &length).as_bytes());
            let _ = client.write_all(text.as_bytes());
        }
    }
}

/// A server that gives every request `with`; its address.
fn serve(with: Answer) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in server.incoming().map_while(Result::ok) {
            std::thread::spawn(move || answer(client, with));
        }
    });
    format!("http://127.0.0.1:{port}/live.mp4?token=secret")
}

/// One test, so that nothing of this process has started Media Foundation
/// before the file does.
#[test]
fn an_address_is_read_beside_a_file_and_alone_and_what_is_no_video_refused() {
    // The files of the scenes start Media Foundation without its network:
    // an address opened while one plays must be read all the same.
    let clip = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/nvenc/h264_256x144_10f.mp4");
    let file = MediaFoundationVideoFiles::new().open(&clip);
    if let Err(reason) = &file {
        assert!(reason.contains("no decoder"), "{reason}");
    }
    a_live_stream_is_decoded_while_it_is_sent();
    drop(file);
    a_live_stream_is_decoded_while_it_is_sent();
    what_is_no_video_is_refused_in_words_that_never_repeat_the_address();
}

fn a_live_stream_is_decoded_while_it_is_sent() {
    let address = serve(Answer::Live);
    let started = Instant::now();
    let mut stream = match MediaFoundationNetworkVideos::new().open(&address) {
        Ok(stream) => stream,
        Err(reason) if reason.contains("no decoder") => {
            eprintln!("skipped: {reason}");
            return;
        }
        Err(reason) => panic!("{reason}"),
    };
    let info = stream.info();
    assert!(info.width > 0 && info.height > 0, "{info:?}");
    let first = stream.next_picture().unwrap().expect("a first picture");
    assert_eq!(first.frame.size(), (info.width, info.height));
    let mut pictures = 1;
    let mut last_ns = first.at_ns;
    while let Some(picture) = stream.next_picture().unwrap() {
        assert!(picture.at_ns > last_ns, "in order");
        last_ns = picture.at_ns;
        pictures += 1;
    }
    assert!(pictures >= 5, "{pictures} pictures");
    // The whole clip takes the server a second: the pictures came along.
    assert!(started.elapsed() >= Duration::from_millis(900));
}

fn what_is_no_video_is_refused_in_words_that_never_repeat_the_address() {
    let reader = MediaFoundationNetworkVideos::new();
    for with in [Answer::Missing, Answer::Text] {
        let refused = reader.open(&serve(with)).err().expect("a refusal");
        assert!(
            !refused.contains("secret") && !refused.contains("127"),
            "{refused}"
        );
        assert!(refused.ends_with('.'), "{refused}");
    }
    // Nothing listens there.
    let gone = {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.local_addr().unwrap().port()
    };
    let refused = reader.open(&format!("http://127.0.0.1:{gone}/live"));
    assert_eq!(refused.err().unwrap(), "The address could not be opened.");
    // A file of this computer is not an address of the network.
    let file = reader.open("file:///C:/Windows/private.mp4").err();
    assert_eq!(file.unwrap(), "The address could not be opened.");
}
