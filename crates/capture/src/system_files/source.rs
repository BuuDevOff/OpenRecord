//! The bytes a container is read from: a file, or what the network sends,
//! which can only be read forwards.

use std::io::{self, Read, Seek, SeekFrom};

/// Bytes read at places the caller chooses.
pub(crate) trait Source: Send {
    /// Read at `at` into `out`: the bytes read, 0 only at the end.
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> io::Result<usize>;

    /// How many bytes there are, when that is known.
    fn length(&self) -> Option<u64>;

    /// Whether any place can be read again.
    fn goes_back(&self) -> bool;
}

/// Fill `out` from `at`.
pub(crate) fn fill(source: &mut dyn Source, mut at: u64, out: &mut [u8]) -> io::Result<()> {
    let mut filled = 0;
    while filled < out.len() {
        match source.read_at(at, &mut out[filled..]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => {
                filled += read;
                at += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The `length` bytes at `at`. A length no file means is found out before
/// its memory is asked for: it is taken as the bytes come.
pub(crate) fn take(source: &mut dyn Source, at: u64, length: usize) -> io::Result<Vec<u8>> {
    const STEP: usize = 1 << 20;
    if source
        .length()
        .is_some_and(|all| at.saturating_add(length as u64) > all)
    {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let mut out = Vec::with_capacity(length.min(STEP));
    while out.len() < length {
        let from = out.len();
        out.resize((from + STEP).min(length), 0);
        fill(source, at + from as u64, &mut out[from..])?;
    }
    Ok(out)
}

/// Up to `length` bytes at `at`: fewer at the end.
pub(crate) fn peek(source: &mut dyn Source, at: u64, length: usize) -> io::Result<Vec<u8>> {
    let mut out = vec![0; length];
    let mut filled = 0;
    while filled < length {
        match source.read_at(at + filled as u64, &mut out[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    out.truncate(filled);
    Ok(out)
}

/// A file, or anything else that can seek.
pub(crate) struct Seekable<R> {
    inner: io::BufReader<R>,
    at: u64,
    length: u64,
}

impl<R: Read + Seek> Seekable<R> {
    pub(crate) fn new(mut inner: R) -> io::Result<Self> {
        let length = inner.seek(SeekFrom::End(0))?;
        inner.rewind()?;
        Ok(Self {
            inner: io::BufReader::with_capacity(64 * 1024, inner),
            at: 0,
            length,
        })
    }
}

impl<R: Read + Seek + Send> Source for Seekable<R> {
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> io::Result<usize> {
        if at >= self.length {
            return Ok(0);
        }
        if at != self.at {
            // Keeps what is buffered when the place is inside it.
            match i64::try_from(i128::from(at) - i128::from(self.at)) {
                Ok(by) => self.inner.seek_relative(by)?,
                Err(_) => {
                    self.inner.seek(SeekFrom::Start(at))?;
                }
            }
            self.at = at;
        }
        let read = self.inner.read(out)?;
        self.at += read as u64;
        Ok(read)
    }

    fn length(&self) -> Option<u64> {
        Some(self.length)
    }

    fn goes_back(&self) -> bool {
        true
    }
}

/// How far back what the network sent can be read again: enough to
/// recognise a container, and for sound and pictures not stored quite in
/// order.
const KEPT: usize = 1 << 20;

/// Bytes that come once, as the network sends them.
pub(crate) struct Forward<R> {
    inner: R,
    /// The last bytes read, the first of them at `from`.
    kept: Vec<u8>,
    from: u64,
}

impl<R: Read> Forward<R> {
    pub(crate) const fn new(inner: R) -> Self {
        Self {
            inner,
            kept: Vec::new(),
            from: 0,
        }
    }
}

impl<R: Read + Send> Source for Forward<R> {
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> io::Result<usize> {
        let Some(back) = at.checked_sub(self.from) else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let mut offset = usize::try_from(back).map_err(|_| io::ErrorKind::InvalidInput)?;
        while offset >= self.kept.len() {
            if self.kept.len() >= 2 * KEPT {
                let dropped = self.kept.len() - KEPT;
                self.kept.drain(..dropped);
                self.from += dropped as u64;
                offset -= dropped;
            }
            let end = self.kept.len();
            self.kept.resize(end + 32 * 1024, 0);
            let read = loop {
                match self.inner.read(&mut self.kept[end..]) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    other => break other,
                }
            };
            self.kept.truncate(end + *read.as_ref().unwrap_or(&0));
            if read? == 0 {
                return Ok(0);
            }
        }
        let ready = &self.kept[offset..];
        let read = ready.len().min(out.len());
        out[..read].copy_from_slice(&ready[..read]);
        Ok(read)
    }

    fn length(&self) -> Option<u64> {
        None
    }

    fn goes_back(&self) -> bool {
        false
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bytes(count: usize) -> Vec<u8> {
        (0..count).map(|at| (at % 251) as u8).collect()
    }

    #[test]
    fn a_file_is_read_anywhere() {
        let data = bytes(200_000);
        let mut source = Seekable::new(Cursor::new(data.clone())).unwrap();
        for at in [150_000, 3, 199_990, 0] {
            let read = take(&mut source, at as u64, 10).unwrap();
            assert_eq!(read, data[at..at + 10]);
        }
        assert!(take(&mut source, 199_995, 10).is_err());
        assert_eq!(peek(&mut source, 199_995, 10).unwrap().len(), 5);
        assert_eq!(source.length(), Some(200_000));
    }

    #[test]
    fn the_network_is_read_forwards_and_a_little_back() {
        let data = bytes(5 << 20);
        let mut source = Forward::new(Cursor::new(data.clone()));
        assert_eq!(peek(&mut source, 0, 8).unwrap(), data[..8]);
        assert_eq!(take(&mut source, 0, 100).unwrap(), data[..100]);
        let far = 4 << 20;
        assert_eq!(
            take(&mut source, far as u64, 9).unwrap(),
            data[far..far + 9]
        );
        let near = far - 100_000;
        assert_eq!(
            take(&mut source, near as u64, 9).unwrap(),
            data[near..near + 9]
        );
        assert!(take(&mut source, 0, 1).is_err(), "gone");
        assert!(take(&mut source, 6 << 20, 1).is_err(), "past the end");
    }
}
