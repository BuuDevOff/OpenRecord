//! Tests of when a connection ends, over a server in memory that sends a
//! byte at a time.

use super::*;

/// A server that never stops sending: `answer`, then zeros, one byte a
/// read. Its sound is closed after `close_after` of them.
struct Trickle {
    answer: Vec<u8>,
    sent: usize,
    close_after: usize,
    sound: Arc<FanOut>,
}

impl Read for Trickle {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        out[0] = self.answer.get(self.sent).copied().unwrap_or(0);
        self.sent += 1;
        if self.sent == self.close_after {
            self.sound.close();
        }
        Ok(1)
    }
}

impl Write for Trickle {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn server(answer: &[u8], close_after: usize) -> Server<Trickle> {
    let sound = FanOut::new(AudioEndpointId::new("network:test"));
    Server {
        stream: Trickle {
            answer: answer.to_vec(),
            sent: 0,
            close_after,
            sound: Arc::clone(&sound),
        },
        sound,
    }
}

fn source() -> NetworkSource {
    NetworkSource::parse("http://desk:8000/live.wav").unwrap()
}

/// The answer of a server of 48 kHz stereo, up to its first sample.
fn answer() -> Vec<u8> {
    let mut answer = b"HTTP/1.0 200 OK\r\n\r\nRIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0".to_vec();
    answer.extend(1_u16.to_le_bytes());
    answer.extend(2_u16.to_le_bytes());
    answer.extend(48_000_u32.to_le_bytes());
    answer.extend(192_000_u32.to_le_bytes());
    answer.extend(4_u16.to_le_bytes());
    answer.extend(16_u16.to_le_bytes());
    answer.extend(b"data\xff\xff\xff\xff");
    answer
}

#[test]
fn a_piece_that_comes_a_byte_at_a_time_ends_with_its_sound() {
    let answer = answer();
    let close_after = answer.len() + 10;
    let (mut body, _) = ask(server(&answer, close_after), &source()).unwrap();
    let mut piece = [0_u8; 960];
    assert_eq!(fill(&mut body, &mut piece), Err(Trouble::Gone));
    assert_eq!(body.server().stream.sent, close_after, "nothing read after");
}

#[test]
fn an_answer_that_comes_a_byte_at_a_time_ends_with_its_sound() {
    // Closed in the head: read on, the head would be no HTTP at 16 KiB.
    let endless = b"HTTP/1.0 200 OK\r\nX-Padding: ";
    assert_eq!(
        ask(server(endless, 100), &source()).err(),
        Some(Trouble::Gone)
    );
}
