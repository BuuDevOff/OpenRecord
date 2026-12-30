//! Reads of a connection that give up after a while.
//!
//! Not with `TcpStream::set_read_timeout`: when the limit of a blocking read
//! runs out just as data arrives, Windows may fail the read with "an
//! overlapped operation is in progress" and write the data into the buffer
//! after the caller took it back. The stream then goes on without those
//! bytes. A read that does not block has no such moment.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::thread;
use std::time::{Duration, Instant};

/// Pause between two looks at a connection that has nothing.
const NAP: Duration = Duration::from_millis(5);

/// Longest pause once [`TimedRead::rest`] lets it grow.
const REST: Duration = Duration::from_millis(50);

/// A connection whose reads fail with [`io::ErrorKind::TimedOut`] after a
/// limit without data. Writes block as they do on the stream itself.
#[derive(Debug)]
pub struct TimedRead {
    stream: TcpStream,
    limit: Duration,
    /// The next pause, and the longest one.
    nap: Duration,
    longest: Duration,
}

impl TimedRead {
    pub fn new(stream: TcpStream, limit: Duration) -> Self {
        Self {
            stream,
            limit,
            nap: NAP,
            longest: NAP,
        }
    }

    /// From now on, let the pause double up to [`REST`] while nothing
    /// comes, over several reads; data takes it back to [`NAP`]. For a
    /// connection that stays quiet for long and whose data can wait that
    /// moment.
    pub fn rest(&mut self) {
        self.longest = REST;
    }

    /// Change how long a read waits.
    pub fn set_limit(&mut self, limit: Duration) {
        self.limit = limit;
    }

    /// What has come within the limit.
    fn wait(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let began = Instant::now();
        loop {
            match self.stream.read(out) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    let left = self.limit.saturating_sub(began.elapsed());
                    if left.is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    thread::sleep(self.nap.min(left));
                    self.nap = (self.nap * 2).min(self.longest);
                }
                read => {
                    self.nap = NAP;
                    return read;
                }
            }
        }
    }
}

impl Read for TimedRead {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.stream.set_nonblocking(true)?;
        let read = self.wait(out);
        self.stream.set_nonblocking(false)?;
        read
    }
}

impl Write for TimedRead {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// Both ends of a connection on loopback.
    fn connection(limit: Duration) -> (TimedRead, TcpStream) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let far = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        far.set_nodelay(true).unwrap();
        (TimedRead::new(listener.accept().unwrap().0, limit), far)
    }

    #[test]
    fn a_read_gives_up_after_its_limit_and_sets_none_on_the_socket() {
        let (mut near, far) = connection(Duration::from_millis(30));
        let asked = Instant::now();
        let error = near.read(&mut [0; 8]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(asked.elapsed() >= Duration::from_millis(30));
        assert_eq!(near.stream.read_timeout().unwrap(), None);
        drop(far);
        assert_eq!(near.read(&mut [0; 8]).unwrap(), 0, "the far end closed");
    }

    #[test]
    fn the_pause_grows_over_quiet_reads_and_data_shortens_it() {
        let limit = Duration::from_millis(50);
        let (mut near, mut far) = connection(limit);
        assert!(near.read(&mut [0; 8]).is_err());
        assert_eq!(near.nap, NAP, "not asked to rest");
        near.rest();
        // Each doubles it at least once, however late its pause ends.
        for _ in 0..4 {
            let asked = Instant::now();
            assert!(near.read(&mut [0; 8]).is_err());
            assert!(asked.elapsed() >= limit);
        }
        assert_eq!(near.nap, REST);
        far.write_all(b"PING").unwrap();
        let mut out = [0; 8];
        assert_eq!(near.read(&mut out).unwrap(), 4);
        assert_eq!(&out[..4], b"PING");
        assert_eq!(near.nap, NAP);
    }

    #[test]
    fn nothing_is_lost_when_data_comes_as_the_limit_runs_out() {
        const WORDS: u32 = 500;
        let limit = Duration::from_millis(1);
        let (mut near, mut far) = connection(limit);
        near.rest();
        let sender = thread::spawn(move || {
            for word in 0..WORDS {
                far.write_all(&word.to_le_bytes()).unwrap();
                thread::sleep(limit);
            }
        });
        let mut heard = Vec::new();
        let mut out = [0; 64];
        loop {
            match near.read(&mut out) {
                Ok(0) => break,
                Ok(read) => heard.extend_from_slice(&out[..read]),
                Err(error) => assert_eq!(error.kind(), io::ErrorKind::TimedOut),
            }
        }
        sender.join().unwrap();
        let sent: Vec<u8> = (0..WORDS).flat_map(u32::to_le_bytes).collect();
        assert_eq!(heard, sent);
    }

    #[test]
    fn a_write_longer_than_the_buffers_waits_for_the_far_end() {
        const LENGTH: usize = 8 << 20;
        let (mut near, mut far) = connection(Duration::from_millis(1));
        assert!(near.read(&mut [0; 8]).is_err(), "nothing yet");
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            let mut heard = vec![0; LENGTH];
            far.read_exact(&mut heard).map(|()| heard)
        });
        near.write_all(&vec![7; LENGTH]).unwrap();
        assert!(reader.join().unwrap().unwrap() == vec![7; LENGTH]);
    }
}
