//! Tests of the request, the answer and the header of a network sound,
//! over a server in memory.

use super::*;
use crate::files::wav::WavSample;

/// A server that answers `answer`; with a `step`, that many bytes at a
/// time, each after one read that times out.
struct Server {
    answer: io::Cursor<Vec<u8>>,
    asked: Vec<u8>,
    step: Option<usize>,
    late: bool,
}

impl Server {
    fn new(answer: Vec<u8>) -> Self {
        Self {
            answer: io::Cursor::new(answer),
            asked: Vec::new(),
            step: None,
            late: false,
        }
    }
}

impl Read for Server {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let Some(step) = self.step else {
            return self.answer.read(out);
        };
        self.late = !self.late;
        if self.late {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let most = out.len().min(step);
        self.answer.read(&mut out[..most])
    }
}

impl Write for Server {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.asked.extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn source() -> NetworkSource {
    NetworkSource::parse("http://desk:8000/live.wav").unwrap()
}

/// A WAV header as `ffmpeg` writes it to a stream: no size known, and a
/// chunk before the samples.
fn header() -> Vec<u8> {
    let mut wav = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0".to_vec();
    wav.extend(1_u16.to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(48_000_u32.to_le_bytes());
    wav.extend(192_000_u32.to_le_bytes());
    wav.extend(4_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"LIST\x04\0\0\0INFOdata\xff\xff\xff\xff");
    wav
}

fn trouble(answer: &[u8]) -> Trouble {
    match ask(Server::new(answer.to_vec()), &source()) {
        Err(trouble) => trouble,
        Ok(_) => panic!("{:?} gives a sound", String::from_utf8_lossy(answer)),
    }
}

fn with_head(head: &str, body: &[u8]) -> Vec<u8> {
    [head.as_bytes(), b"\r\n\r\n", body].concat()
}

#[test]
fn a_bare_body_is_read_from_its_first_sample() {
    let sound = [header(), b"samples!".to_vec()].concat();
    let answer = with_head("HTTP/1.0 200 OK\r\nContent-Type: audio/wav", &sound);
    let (mut body, format) = ask(Server::new(answer), &source()).unwrap();
    assert_eq!((format.sample_rate, format.channels), (48_000, 2));
    assert_eq!(format.sample, WavSample::I16);
    let mut samples = Vec::new();
    body.read_to_end(&mut samples).unwrap();
    assert_eq!(samples, b"samples!");
    let asked = String::from_utf8(body.server().asked.clone()).unwrap();
    assert!(asked.starts_with("GET /live.wav HTTP/1.0\r\nHost: desk:8000\r\n"));
    assert!(asked.ends_with("\r\n\r\n"));
}

#[test]
fn a_body_in_chunks_is_put_together_however_it_comes() {
    let sound = [header(), b"samples!".to_vec()].concat();
    let (first, second) = sound.split_at(30);
    let mut chunks = format!("{:x}\r\n", first.len()).into_bytes();
    chunks.extend(first);
    chunks.extend(format!("\r\n{:X};last=no\r\n", second.len()).as_bytes());
    chunks.extend(second);
    chunks.extend(b"\r\n0\r\n\r\n");
    let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked";
    let (mut body, _) = ask(Server::new(with_head(head, &chunks)), &source()).unwrap();
    let mut samples = Vec::new();
    body.read_to_end(&mut samples).unwrap();
    assert_eq!(samples, b"samples!");

    // A byte at a time, each after a timeout.
    let mut server = Server::new(chunks);
    server.step = Some(1);
    let mut body = Body {
        reader: BufReader::new(server),
        chunk: Some(Chunk::default()),
    };
    let mut read: Vec<u8> = Vec::new();
    loop {
        let mut some = [0_u8; 7];
        match body.read(&mut some) {
            Ok(0) => break,
            Ok(count) => read.extend(&some[..count]),
            Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
        }
    }
    assert_eq!(read, sound);
}

#[test]
fn what_is_no_live_wav_says_what_it_is() {
    assert_eq!(trouble(b""), Trouble::NotHttp);
    assert_eq!(trouble(b"SSH-2.0-x\r\n"), Trouble::NotHttp);
    assert_eq!(trouble(b"HTTP/1.0 200"), Trouble::NotHttp);
    assert_eq!(trouble(&vec![b'a'; 100_000]), Trouble::NotHttp);
    for code in [302_u16, 401, 404] {
        let head = format!("HTTP/1.1 {code} No");
        assert_eq!(trouble(&with_head(&head, b"")), Trouble::Status(code));
    }
    let ok = "HTTP/1.0 200 OK";
    let tagged = with_head(ok, b"ID3 not a wave file");
    assert_eq!(trouble(&tagged), Trouble::NotWav);
    let gzip = "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip";
    assert_eq!(trouble(&with_head(gzip, &header())), Trouble::NotHttp);
    // A header cut short, and one that hides behind megabytes.
    assert_eq!(trouble(&with_head(ok, &header()[..20])), Trouble::Gone);
    let mut hidden = b"RIFF\xff\xff\xff\xffWAVEjunk\0\0\0\x10".to_vec();
    hidden.extend(vec![0; 200_000]);
    assert_eq!(trouble(&with_head(ok, &hidden)), Trouble::Gone);
}

#[test]
fn a_chunk_size_that_is_none_ends_the_body() {
    let long = "1".repeat(300);
    for size in ["zz\r\n", "-1\r\n", "fffffffffffffffff\r\n", "\r\n", &long] {
        let mut body = Body {
            reader: BufReader::new(io::Cursor::new(size.as_bytes().to_vec())),
            chunk: Some(Chunk::default()),
        };
        let error = body.read(&mut [0; 4]).expect_err(size);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{size}");
    }
}
