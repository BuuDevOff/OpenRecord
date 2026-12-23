//! The sound a server answers with: one HTTP request, its answer's body
//! and the WAV header in front of the samples (ADR-0323).
//!
//! What small servers of a live sound do is taken, and no more: `ffmpeg
//! -listen` answers in chunks even to an HTTP/1.0 request, VLC with a
//! bare body. A redirection, a login and any other format are refused. A
//! WAV header is read by the reader of WAV files
//! ([`files::wav`](crate::files::wav)), over a stream that only goes
//! ahead.
//!
//! The server is not trusted: every length it declares is bounded, and
//! nothing is allocated by one.

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};

use openrecord_domain::audio_routing::NetworkSource;

use crate::files::wav::{read_format, WavError, WavFormat};

/// Longest answer before its body.
const MAX_HEAD: usize = 16 * 1024;

/// Longest line that gives the size of a chunk.
const MAX_CHUNK_LINE: usize = 256;

/// Most bytes of other WAV chunks before the samples.
const MAX_SKIPPED: u64 = 64 * 1024;

/// Why a server gives no sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// It cannot be reached, went away or broke off.
    Gone,
    /// It answered something else than the sound: this status.
    Status(u16),
    /// It is no HTTP server.
    NotHttp,
    /// What it sends is not WAV, or not a WAV that is read.
    NotWav,
    /// It sends much faster than the sound plays: a file.
    NotLive,
}

impl From<io::Error> for Trouble {
    fn from(_: io::Error) -> Self {
        Self::Gone
    }
}

/// The request for the sound of `source`.
fn request(source: &NetworkSource) -> String {
    format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: OpenRecord\r\nAccept: audio/wav, */*\r\n\
         Connection: close\r\n\r\n",
        source.path(),
        source.authority()
    )
}

/// Ask `server` for the sound of `source` and read up to its first
/// sample.
///
/// # Errors
///
/// Why there is no sound to read.
pub fn ask<S: Read + Write>(
    mut server: S,
    source: &NetworkSource,
) -> Result<(Body<S>, WavFormat), Trouble> {
    server.write_all(request(source).as_bytes())?;
    server.flush()?;
    let mut reader = BufReader::new(server);
    let chunked = read_head(&mut reader)?;
    let mut body = Body {
        reader,
        chunk: chunked.then(Chunk::default),
    };
    let mut forward = Forward {
        reader: &mut body,
        position: 0,
        skipped: 0,
    };
    let format = read_format(&mut forward).map_err(|error| match error {
        WavError::Io(_) => Trouble::Gone,
        _ => Trouble::NotWav,
    })?;
    Ok((body, format))
}

/// One line of the answer, without its end, of at most `left` bytes.
fn read_line<R: BufRead>(reader: &mut R, left: &mut usize) -> Result<Vec<u8>, Trouble> {
    let mut line = Vec::new();
    let mut limited = reader.take(u64::try_from(*left).unwrap_or(0));
    let read = limited.read_until(b'\n', &mut line)?;
    *left -= read;
    if line.pop() != Some(b'\n') {
        return Err(Trouble::NotHttp);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(line)
}

/// Read the answer's head; whether its body comes in chunks.
fn read_head<R: BufRead>(reader: &mut R) -> Result<bool, Trouble> {
    let mut left = MAX_HEAD;
    let status = read_line(reader, &mut left)?;
    let status = std::str::from_utf8(&status).map_err(|_| Trouble::NotHttp)?;
    let mut words = status.split(' ');
    if !words.next().is_some_and(|w| w.starts_with("HTTP/1.")) {
        return Err(Trouble::NotHttp);
    }
    let code = words.next().and_then(|code| code.parse().ok());
    match code.ok_or(Trouble::NotHttp)? {
        200 => {}
        code => return Err(Trouble::Status(code)),
    }
    let mut chunked = false;
    loop {
        let line = read_line(reader, &mut left)?;
        if line.is_empty() {
            return Ok(chunked);
        }
        let line = String::from_utf8_lossy(&line).to_ascii_lowercase();
        if let Some(coding) = line.strip_prefix("transfer-encoding:") {
            if coding.trim() != "chunked" {
                return Err(Trouble::NotHttp);
            }
            chunked = true;
        }
    }
}

/// Where the reading of a chunked body is. Kept between reads: a read
/// that times out in the middle of a size goes on from there.
#[derive(Debug, Default)]
struct Chunk {
    /// Bytes left of the chunk.
    left: u64,
    /// The line being read: the end of a chunk, or the size of the next.
    line: Vec<u8>,
    /// A chunk was read whole: its line end comes before the next size.
    after: bool,
    /// The last chunk was read.
    over: bool,
}

impl Chunk {
    /// Take one byte of a size line; whether it completed a size.
    fn take(&mut self, byte: u8) -> io::Result<bool> {
        if byte != b'\n' {
            if self.line.len() >= MAX_CHUNK_LINE {
                return Err(malformed());
            }
            self.line.push(byte);
            return Ok(false);
        }
        let line = std::mem::take(&mut self.line);
        let line = line.trim_ascii();
        if std::mem::take(&mut self.after) {
            return if line.is_empty() {
                Ok(false)
            } else {
                Err(malformed())
            };
        }
        // An extension after the size means nothing here.
        let size = line.split(|b| *b == b';').next().unwrap_or_default();
        let size = std::str::from_utf8(size.trim_ascii()).map_err(|_| malformed())?;
        self.left = u64::from_str_radix(size, 16).map_err(|_| malformed())?;
        self.over = self.left == 0;
        Ok(true)
    }
}

/// The body of the answer.
#[derive(Debug)]
pub struct Body<R> {
    reader: BufReader<R>,
    /// `None` for a body that is not in chunks.
    chunk: Option<Chunk>,
}

impl<R> Body<R> {
    /// What the body is read from.
    pub fn server(&self) -> &R {
        self.reader.get_ref()
    }

    /// The same, to change how it is read.
    pub fn server_mut(&mut self) -> &mut R {
        self.reader.get_mut()
    }
}

fn malformed() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

impl<R: Read> Read for Body<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let Some(chunk) = &mut self.chunk else {
            return self.reader.read(out);
        };
        while chunk.left == 0 {
            let mut byte = [0_u8];
            if chunk.over || out.is_empty() || self.reader.read(&mut byte)? == 0 {
                return Ok(0);
            }
            chunk.take(byte[0])?;
        }
        let most = usize::try_from(chunk.left).map_or(out.len(), |left| left.min(out.len()));
        let read = self.reader.read(&mut out[..most])?;
        chunk.left -= read as u64;
        chunk.after = chunk.left == 0;
        Ok(read)
    }
}

/// A stream read as the reader of files reads a file: it has no end, and
/// a seek only skips ahead, over a little.
struct Forward<'a, R> {
    reader: &'a mut R,
    position: u64,
    skipped: u64,
}

impl<R: Read> Read for Forward<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(out)?;
        self.position += read as u64;
        Ok(read)
    }
}

impl<R: Read> Seek for Forward<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match to {
            // No end: as long as any file can be.
            SeekFrom::End(_) => Ok(i64::MAX.unsigned_abs()),
            SeekFrom::Start(at) => {
                let ahead = at.checked_sub(self.position).ok_or_else(malformed)?;
                self.skipped = self.skipped.saturating_add(ahead);
                if self.skipped > MAX_SKIPPED {
                    return Err(malformed());
                }
                let mut over = (&mut *self.reader).take(ahead);
                let skipped = io::copy(&mut over, &mut io::sink())?;
                self.position += skipped;
                if skipped < ahead {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                Ok(self.position)
            }
            SeekFrom::Current(_) => Err(malformed()),
        }
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
