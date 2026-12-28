//! Messages on the socket, without allocating for each.
//!
//! A message is a 20-byte header (length, channel, offset, flags) and its
//! payload. The channel says what the payload is: a control message for
//! `u32::MAX`, else sound of the stream with that channel. [`Inbox`]
//! cuts the byte stream into messages inside one buffer; stream threads
//! read through it in real time.

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use pulseaudio::protocol::{
    encode_command_message, encode_descriptor, Command, Descriptor, DescriptorFlags,
    TagStructReader, DESCRIPTOR_SIZE,
};
use rustix::event::{poll, PollFd, PollFlags, Timespec};

/// Channel of a control message.
const CONTROL: u32 = u32::MAX;

/// Bytes of the tag and the number that start a control message: two
/// tagged 32-bit integers.
const CONTROL_HEAD: usize = 10;

/// Longest payload accepted, as the server's own limit.
const MAX_PAYLOAD: usize = 16 * 1024 * 1024;

/// Longest wait for room in the socket. It holds far more than a stream
/// writes at once, so a full one means the server stopped reading.
const SEND_TIMEOUT: Duration = Duration::from_millis(500);

/// One message.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Message<'a> {
    /// Sound of the record stream `channel`.
    Audio {
        /// The stream.
        channel: u32,
        /// Its samples.
        data: &'a [u8],
    },
    /// A command of the server, or its answer to one.
    Control {
        /// What it is (`CommandTag`).
        tag: u32,
        /// The number of the request answered.
        seq: u32,
        /// What follows, a tag structure.
        body: &'a [u8],
    },
}

/// The bytes received and not handled yet.
#[derive(Debug)]
pub(super) struct Inbox {
    buffer: Vec<u8>,
    start: usize,
    end: usize,
}

impl Inbox {
    /// Room for `capacity` bytes. It grows only for a message longer than
    /// that, which the server sends to answer a list, never to a stream.
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            buffer: vec![0; capacity.max(DESCRIPTOR_SIZE)],
            start: 0,
            end: 0,
        }
    }

    /// Read what the socket holds, up to the room there is. `Ok(false)`
    /// when it held nothing.
    ///
    /// # Errors
    ///
    /// `UnexpectedEof` when the server closed the connection.
    pub(super) fn receive(&mut self, mut socket: &UnixStream) -> io::Result<bool> {
        if self.start > 0 {
            self.buffer.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        if let Some(length) = self.pending_length() {
            if length > self.buffer.len() {
                self.buffer.resize(length, 0);
            }
        }
        if self.end == self.buffer.len() {
            return Ok(true);
        }
        loop {
            return match socket.read(&mut self.buffer[self.end..]) {
                Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => {
                    self.end += count;
                    Ok(true)
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(false),
                Err(error) => Err(error),
            };
        }
    }

    /// Bytes of the message at the front, header included, once its
    /// header is there.
    fn pending_length(&self) -> Option<usize> {
        let header = self.buffer[self.start..self.end].first_chunk::<4>()?;
        let payload = usize::try_from(u32::from_be_bytes(*header)).unwrap_or(usize::MAX);
        Some(payload.saturating_add(DESCRIPTOR_SIZE))
    }

    /// The next whole message.
    ///
    /// # Errors
    ///
    /// `InvalidData` when the bytes are not messages of the protocol.
    pub(super) fn next(&mut self) -> io::Result<Option<Message<'_>>> {
        let Some(length) = self.pending_length() else {
            return Ok(None);
        };
        if length > MAX_PAYLOAD {
            return Err(ErrorKind::InvalidData.into());
        }
        if self.end - self.start < length {
            return Ok(None);
        }
        let message = &self.buffer[self.start..self.start + length];
        self.start += length;
        let channel = u32::from_be_bytes([message[4], message[5], message[6], message[7]]);
        let payload = &message[DESCRIPTOR_SIZE..];
        if channel != CONTROL {
            return Ok(Some(Message::Audio {
                channel,
                data: payload,
            }));
        }
        let integer = |at: usize| match payload.get(at..at + 5) {
            Some(&[b'L', a, b, c, d]) => Ok(u32::from_be_bytes([a, b, c, d])),
            _ => Err(io::Error::from(ErrorKind::InvalidData)),
        };
        Ok(Some(Message::Control {
            tag: integer(0)?,
            seq: integer(5)?,
            body: &payload[CONTROL_HEAD..],
        }))
    }
}

/// The first integer of a control message, such as the channel of the
/// stream it is about.
pub(super) fn first_integer(body: &[u8]) -> Option<u32> {
    let mut body = body;
    TagStructReader::new(&mut body, 0).read_u32().ok()
}

/// Wait until one of `descriptors` is ready, at most `timeout`. Returns
/// whether one is.
pub(super) fn wait(descriptors: &mut [PollFd<'_>], timeout: Duration) -> io::Result<bool> {
    let timeout = Timespec {
        tv_sec: i64::try_from(timeout.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: i64::from(timeout.subsec_nanos()),
    };
    match poll(descriptors, Some(&timeout)) {
        Ok(ready) => Ok(ready > 0),
        // A signal: nothing is ready, the caller waits again.
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Write all of `bytes` on the non-blocking `socket`.
pub(super) fn send(mut socket: &UnixStream, mut bytes: &[u8]) -> io::Result<()> {
    let mut deadline = None;
    while !bytes.is_empty() {
        match socket.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => bytes = &bytes[count..],
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                let deadline = *deadline.get_or_insert_with(|| Instant::now() + SEND_TIMEOUT);
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                wait(&mut [PollFd::new(&socket, PollFlags::OUT)], left)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Send `command`, whose parameters are a few integers, without
/// allocating.
pub(super) fn send_small(
    socket: &UnixStream,
    seq: u32,
    command: &Command,
    version: u16,
) -> io::Result<()> {
    let mut bytes = [0_u8; 128];
    let length = encode_command_message(&mut bytes[..], seq, command, version)
        .map_err(|_| io::Error::from(ErrorKind::InvalidInput))?;
    send(socket, &bytes[..length])
}

/// Write the header of `length` bytes of sound for stream `channel` in
/// front of them: `message` starts with [`DESCRIPTOR_SIZE`] free bytes.
pub(super) fn write_audio_header(message: &mut [u8], channel: u32, length: u32) {
    if let Some(header) = message.first_chunk_mut::<DESCRIPTOR_SIZE>() {
        encode_descriptor(
            header,
            &Descriptor {
                length,
                channel,
                offset: 0,
                flags: DescriptorFlags::empty(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(channel: u32, data: &[u8]) -> Vec<u8> {
        let mut message = vec![0; DESCRIPTOR_SIZE];
        message.extend_from_slice(data);
        write_audio_header(&mut message, channel, u32::try_from(data.len()).unwrap());
        message
    }

    #[test]
    fn messages_are_cut_out_of_the_stream_whatever_the_reads() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let mut bytes = audio(3, &[1, 2, 3, 4]);
        let mut control = Vec::new();
        encode_command_message(&mut control, 7, &Command::GetServerInfo, 35).unwrap();
        bytes.extend_from_slice(&control);
        bytes.extend(audio(4, &[9; 100]));

        // Smaller than the last message: the inbox grows for it.
        let mut inbox = Inbox::new(64);
        let mut seen = Vec::new();
        for byte in bytes.chunks(7) {
            send(&theirs, byte).unwrap();
            assert!(inbox.receive(&ours).unwrap());
            while let Some(message) = inbox.next().unwrap() {
                seen.push(match message {
                    Message::Audio { channel, data } => (channel, 0, data.len()),
                    Message::Control { tag, seq, body } => (tag, seq, body.len()),
                });
            }
        }
        assert_eq!(seen, [(3, 0, 4), (20, 7, 0), (4, 0, 100)]);
        assert!(!inbox.receive(&ours).unwrap());
        drop(theirs);
        assert_eq!(
            inbox.receive(&ours).unwrap_err().kind(),
            ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn bytes_that_are_no_message_are_refused() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        send(&theirs, &audio(CONTROL, &[0; 12])).unwrap();
        let mut inbox = Inbox::new(64);
        inbox.receive(&ours).unwrap();
        assert!(inbox.next().is_err());
    }

    #[test]
    fn a_socket_nobody_reads_ends_in_a_timeout() {
        let (ours, _theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let error = send(&ours, &vec![0; 32 * 1024 * 1024]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
    }
}
