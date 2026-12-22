//! A pipe in memory between the host and a component's thread: what the
//! two pipes of a plugin process are to its supervisor. Closing it from
//! either side wakes whoever waits on it, so ending a component never
//! waits for a queue to empty.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::protocol::MAX_FRAME_BYTES;

/// Bytes the pipe holds before a write waits: one whole frame.
const CAPACITY: usize = MAX_FRAME_BYTES + 4;

#[derive(Debug, Default)]
struct Buffer {
    bytes: VecDeque<u8>,
    closed: bool,
}

/// What the two ends share, and a third party may close.
#[derive(Debug, Default)]
pub(super) struct Channel {
    buffer: Mutex<Buffer>,
    changed: Condvar,
}

impl Channel {
    fn lock(&self) -> MutexGuard<'_, Buffer> {
        self.buffer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, buffer: MutexGuard<'a, Buffer>) -> MutexGuard<'a, Buffer> {
        self.changed
            .wait(buffer)
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Refuse every later write. What was written can still be read.
    pub(super) fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }
}

/// The end that writes. Closes the pipe when dropped.
#[derive(Debug)]
pub(super) struct Writer(Arc<Channel>);

/// The end that reads. Closes the pipe when dropped.
#[derive(Debug)]
pub(super) struct Reader(Arc<Channel>);

/// A new, empty pipe.
pub(super) fn pipe() -> (Writer, Reader, Arc<Channel>) {
    let channel = Arc::new(Channel::default());
    (
        Writer(Arc::clone(&channel)),
        Reader(Arc::clone(&channel)),
        channel,
    )
}

impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let mut buffer = self.0.lock();
        loop {
            if buffer.closed {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let room = CAPACITY.saturating_sub(buffer.bytes.len());
            if room > 0 {
                let written = room.min(bytes.len());
                buffer.bytes.extend(&bytes[..written]);
                drop(buffer);
                self.0.changed.notify_all();
                return Ok(written);
            }
            buffer = self.0.wait(buffer);
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Reader {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if into.is_empty() {
            return Ok(0);
        }
        let mut buffer = self.0.lock();
        while buffer.bytes.is_empty() {
            if buffer.closed {
                return Ok(0);
            }
            buffer = self.0.wait(buffer);
        }
        // `VecDeque` reads what it holds and never fails.
        let read = buffer.bytes.read(into)?;
        drop(buffer);
        self.0.changed.notify_all();
        Ok(read)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_in_order_past_the_capacity() {
        let (mut writer, mut reader, _) = pipe();
        let sent: Vec<u8> = (0..251).cycle().take(CAPACITY * 3).collect();
        let expected = sent.clone();
        let writing = std::thread::spawn(move || writer.write_all(&sent));
        let mut received = Vec::new();
        // The writer closes the pipe as its thread ends.
        reader.read_to_end(&mut received).unwrap();
        writing.join().unwrap().unwrap();
        assert!(received == expected);
    }

    #[test]
    fn closing_wakes_a_waiting_reader_and_a_waiting_writer() {
        let (writer, mut reader, channel) = pipe();
        let reading = std::thread::spawn(move || reader.read(&mut [0; 8]).unwrap());
        channel.close();
        assert_eq!(reading.join().unwrap(), 0);
        drop(writer);

        let (mut writer, reader, channel) = pipe();
        writer.write_all(&vec![0; CAPACITY]).unwrap();
        let writing = std::thread::spawn(move || writer.write(&[1]).unwrap_err().kind());
        channel.close();
        assert_eq!(writing.join().unwrap(), io::ErrorKind::BrokenPipe);
        drop(reader);
    }
}
