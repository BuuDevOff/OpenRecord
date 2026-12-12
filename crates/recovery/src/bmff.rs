//! Reading ISO BMFF (ISO/IEC 14496-12) boxes for the recovery walker
//! (ADR-0025).
//!
//! A box starts with a 32-bit big-endian size and a four-character type.
//! A size of 1 means a 64-bit `largesize` follows the type. A size of 0
//! means "to the end of the file"; the ADR-0010 writer never writes it, so
//! it is rejected here. Every read is bounds-checked and every offset is
//! computed with checked arithmetic: nothing here panics on any input.

use std::io::{self, Read, Seek, SeekFrom};

/// Bounds-checked big-endian reader over a box body held in memory.
#[derive(Debug, Clone)]
pub(crate) struct Fields<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    pub(crate) fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(len)?;
        let bytes = self.data.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    pub(crate) fn skip(&mut self, len: usize) -> Option<()> {
        self.bytes(len).map(|_| ())
    }

    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.bytes(1).map(|bytes| bytes[0])
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.bytes(4)?.try_into().ok()?))
    }

    pub(crate) fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.bytes(8)?.try_into().ok()?))
    }

    pub(crate) fn i32(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.bytes(4)?.try_into().ok()?))
    }

    pub(crate) fn fourcc(&mut self) -> Option<[u8; 4]> {
        self.bytes(4)?.try_into().ok()
    }

    /// Version byte and 24-bit flags of a full box.
    pub(crate) fn version_and_flags(&mut self) -> Option<(u8, u32)> {
        let word = self.u32()?;
        Some((word.to_be_bytes()[0], word & 0x00FF_FFFF))
    }

    pub(crate) fn remaining(&self) -> usize {
        self.data.len() - self.at
    }
}

/// A box header read from a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BoxHeader {
    /// Four-character type.
    pub kind: [u8; 4],
    /// Offset of the box in the file.
    pub start: u64,
    /// 8, or 16 with a `largesize`.
    pub header_len: u64,
    /// Offset just past the box. May lie past the end of the file.
    pub end: u64,
}

impl BoxHeader {
    pub(crate) fn body_start(&self) -> u64 {
        self.start + self.header_len
    }

    pub(crate) fn body_len(&self) -> u64 {
        self.end - self.body_start()
    }
}

/// What was found where a box header should start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeaderRead {
    /// A header; the box may still end past the end of the file.
    Box(BoxHeader),
    /// The file ends inside the header, or the box size overflows.
    Cut,
    /// Eight zero bytes: space that was never written.
    Unwritten,
    /// Size 0, "to the end of the file", which recordings never use.
    ZeroSize,
    /// A size smaller than the header itself.
    TooSmall,
}

/// Read the box header at `at` of a source `len` bytes long. Reads at most
/// 16 bytes.
pub(crate) fn read_header<R: Read + Seek>(
    source: &mut R,
    at: u64,
    len: u64,
) -> io::Result<HeaderRead> {
    let available = len.saturating_sub(at);
    if available < 8 {
        return Ok(HeaderRead::Cut);
    }
    let mut head = [0_u8; 8];
    source.seek(SeekFrom::Start(at))?;
    source.read_exact(&mut head)?;
    if head == [0; 8] {
        return Ok(HeaderRead::Unwritten);
    }
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    let kind = [head[4], head[5], head[6], head[7]];
    let (size, header_len) = match size {
        0 => return Ok(HeaderRead::ZeroSize),
        1 => {
            if available < 16 {
                return Ok(HeaderRead::Cut);
            }
            let mut large = [0_u8; 8];
            source.read_exact(&mut large)?;
            (u64::from_be_bytes(large), 16)
        }
        size => (u64::from(size), 8),
    };
    if size < header_len {
        return Ok(HeaderRead::TooSmall);
    }
    let Some(end) = at.checked_add(size) else {
        return Ok(HeaderRead::Cut);
    };
    Ok(HeaderRead::Box(BoxHeader {
        kind,
        start: at,
        header_len,
        end,
    }))
}

/// Read the body of `header` from `source`. The caller has checked that it
/// lies inside the file and is small enough to hold in memory.
pub(crate) fn read_body<R: Read + Seek>(source: &mut R, header: &BoxHeader) -> io::Result<Vec<u8>> {
    let len = usize::try_from(header.body_len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "box body too large"))?;
    let mut body = vec![0_u8; len];
    source.seek(SeekFrom::Start(header.body_start()))?;
    source.read_exact(&mut body)?;
    Ok(body)
}

/// A child box inside a body held in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Child<'a> {
    pub kind: [u8; 4],
    pub body: &'a [u8],
}

/// A child box whose size is impossible: 0, smaller than its header,
/// running past its parent, or a header cut by the end of its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BadChild;

/// The child boxes of `body`, in order. Iteration ends after the first
/// malformed child, which is yielded as an error.
pub(crate) fn children(body: &[u8]) -> Children<'_> {
    Children {
        body,
        at: 0,
        failed: false,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Children<'a> {
    body: &'a [u8],
    at: usize,
    failed: bool,
}

impl<'a> Iterator for Children<'a> {
    type Item = Result<Child<'a>, BadChild>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.at == self.body.len() {
            return None;
        }
        if let Some((child, end)) = child_at(self.body, self.at) {
            self.at = end;
            Some(Ok(child))
        } else {
            self.failed = true;
            Some(Err(BadChild))
        }
    }
}

fn child_at(body: &[u8], at: usize) -> Option<(Child<'_>, usize)> {
    let mut fields = Fields::new(body.get(at..)?);
    let size = fields.u32()?;
    let kind = fields.fourcc()?;
    let (size, header_len) = match size {
        0 => return None,
        1 => (usize::try_from(fields.u64()?).ok()?, 16),
        size => (usize::try_from(size).ok()?, 8),
    };
    if size < header_len {
        return None;
    }
    let end = at.checked_add(size)?;
    let body = body.get(at + header_len..end)?;
    Some((Child { kind, body }, end))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use super::*;

    /// A box with a 32-bit size.
    pub(crate) fn bx(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(body.len() + 8)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(body);
        out
    }

    /// A full box: version, 24-bit flags, then the body.
    pub(crate) fn full(kind: [u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut content = vec![version];
        content.extend_from_slice(&flags.to_be_bytes()[1..]);
        content.extend_from_slice(body);
        bx(kind, &content)
    }

    fn header_of(data: &[u8], at: u64) -> HeaderRead {
        read_header(&mut Cursor::new(data), at, data.len() as u64).unwrap()
    }

    #[test]
    fn a_plain_header_is_read() {
        let data = bx(*b"free", &[1, 2, 3]);
        assert_eq!(
            header_of(&data, 0),
            HeaderRead::Box(BoxHeader {
                kind: *b"free",
                start: 0,
                header_len: 8,
                end: 11,
            })
        );
        let HeaderRead::Box(header) = header_of(&data, 0) else {
            unreachable!()
        };
        assert_eq!((header.body_start(), header.body_len()), (8, 3));
        assert_eq!(
            read_body(&mut Cursor::new(&data), &header).unwrap(),
            [1, 2, 3]
        );
    }

    #[test]
    fn a_largesize_header_is_read() {
        let mut data = vec![0, 0, 0, 1];
        data.extend_from_slice(b"mdat");
        data.extend_from_slice(&20_u64.to_be_bytes());
        data.extend_from_slice(&[9; 4]);
        assert_eq!(
            header_of(&data, 0),
            HeaderRead::Box(BoxHeader {
                kind: *b"mdat",
                start: 0,
                header_len: 16,
                end: 20,
            })
        );
        // A box larger than the file is still a header; the caller sees
        // that it ends past the end.
        let mut huge = vec![0xAA; 8];
        huge.extend_from_slice(&data[..8]);
        huge.extend_from_slice(&(u64::MAX - 4).to_be_bytes());
        assert_eq!(header_of(&huge, 8), HeaderRead::Cut, "overflow");
        let mut big = data.clone();
        big[8..16].copy_from_slice(&(1_u64 << 40).to_be_bytes());
        assert!(matches!(header_of(&big, 0), HeaderRead::Box(h) if h.end == 1 << 40));
        // Cut inside the largesize field.
        assert_eq!(header_of(&data[..12], 0), HeaderRead::Cut);
        // A largesize below 16 is impossible.
        let mut small = data;
        small[8..16].copy_from_slice(&15_u64.to_be_bytes());
        assert_eq!(header_of(&small, 0), HeaderRead::TooSmall);
    }

    #[test]
    fn impossible_and_missing_headers_are_told_apart() {
        assert_eq!(
            header_of(&[0, 0, 0, 8, b'f', b'r', b'e'], 0),
            HeaderRead::Cut
        );
        assert_eq!(header_of(&bx(*b"free", &[]), 8), HeaderRead::Cut);
        assert_eq!(header_of(&[0; 32], 0), HeaderRead::Unwritten);
        assert_eq!(
            header_of(&[0, 0, 0, 0, b'm', b'd', b'a', b't'], 0),
            HeaderRead::ZeroSize
        );
        assert_eq!(
            header_of(&[0, 0, 0, 7, b'f', b'r', b'e', b'e'], 0),
            HeaderRead::TooSmall
        );
        // A header past the end of the source.
        assert_eq!(header_of(&[1, 2, 3], 10), HeaderRead::Cut);
    }

    #[test]
    fn children_are_iterated_until_the_first_bad_one() {
        let mut body = bx(*b"aaaa", &[1]);
        body.extend(full(*b"bbbb", 1, 0x0A_0B0C, &[2, 3]));
        let kinds: Vec<_> = children(&body)
            .map(|child| child.map(|child| (child.kind, child.body.len())))
            .collect();
        assert_eq!(kinds, vec![Ok((*b"aaaa", 1)), Ok((*b"bbbb", 6))]);

        let mut fields = Fields::new(children(&body).nth(1).unwrap().unwrap().body);
        assert_eq!(fields.version_and_flags(), Some((1, 0x0A_0B0C)));
        assert_eq!(fields.remaining(), 2);

        // Trailing bytes too short for a header, a child past its parent,
        // a size of zero, a size below the header.
        for bad in [
            vec![0, 0, 0],
            vec![0, 0, 0, 20, b'x', b'x', b'x', b'x'],
            vec![0, 0, 0, 0, b'x', b'x', b'x', b'x'],
            vec![0, 0, 0, 4, b'x', b'x', b'x', b'x'],
        ] {
            let mut data = bx(*b"good", &[]);
            data.extend(&bad);
            let found: Vec<_> = children(&data).collect();
            assert_eq!(found.len(), 2, "{bad:?}");
            assert!(found[0].is_ok());
            assert_eq!(found[1], Err(BadChild), "{bad:?}");
        }
        // A child with a largesize.
        let mut large = vec![0, 0, 0, 1];
        large.extend_from_slice(b"larg");
        large.extend_from_slice(&17_u64.to_be_bytes());
        large.push(7);
        let found: Vec<_> = children(&large).collect();
        assert_eq!(
            found,
            vec![Ok(Child {
                kind: *b"larg",
                body: &[7]
            })]
        );
        assert_eq!(children(&[]).count(), 0);
    }

    #[test]
    fn fields_never_read_past_their_data() {
        let mut fields = Fields::new(&[1, 2, 3, 4, 5]);
        assert_eq!(fields.u32(), Some(0x0102_0304));
        assert_eq!(fields.u32(), None);
        assert_eq!(fields.u8(), Some(5));
        assert_eq!(fields.u8(), None);
        assert_eq!(fields.skip(usize::MAX), None);
        let mut fields = Fields::new(&[0xFF, 0xFF, 0xFF, 0xFE, 0, 0, 0, 0, 0, 0, 0, 9]);
        assert_eq!(fields.i32(), Some(-2));
        assert_eq!(fields.u64(), Some(9));
    }
}
