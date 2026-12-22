//! Reading and writing EBML (RFC 8794) for the Matroska walker and the
//! copies of Matroska recordings (ADR-0073).
//!
//! An element is its ID (1 to 4 bytes, the length marker kept in the
//! value), its data size as a variable-length integer of 1 to 8 bytes,
//! then its data. A size whose value bits are all ones means "unknown":
//! such an element runs until an element that cannot be its child. Every
//! read is bounds-checked and every offset computed with checked
//! arithmetic: nothing here panics on any input.
//!
//! The element IDs are written here again rather than shared with the
//! muxing adapter, which recovery must not depend on (ADR-0002, ADR-0025).
//! They are those of the in-repo writer and its separate test reader; the
//! Matroska specification (RFC 9559) was not consulted for them here.

use std::io::{self, Read, Seek, SeekFrom};

/// Element IDs, with their length marker.
pub(crate) mod id {
    pub(crate) const EBML: u32 = 0x1A45_DFA3;
    pub(crate) const DOC_TYPE: u32 = 0x4282;
    pub(crate) const SEGMENT: u32 = 0x1853_8067;
    pub(crate) const SEEK_HEAD: u32 = 0x114D_9B74;
    pub(crate) const SEEK: u32 = 0x4DBB;
    pub(crate) const SEEK_ID: u32 = 0x53AB;
    pub(crate) const SEEK_POSITION: u32 = 0x53AC;
    pub(crate) const INFO: u32 = 0x1549_A966;
    pub(crate) const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
    pub(crate) const DURATION: u32 = 0x4489;
    pub(crate) const MUXING_APP: u32 = 0x4D80;
    pub(crate) const TRACKS: u32 = 0x1654_AE6B;
    pub(crate) const TRACK_ENTRY: u32 = 0xAE;
    pub(crate) const TRACK_NUMBER: u32 = 0xD7;
    pub(crate) const TRACK_TYPE: u32 = 0x83;
    pub(crate) const CODEC_ID: u32 = 0x86;
    pub(crate) const DEFAULT_DURATION: u32 = 0x23_E383;
    pub(crate) const CODEC_DELAY: u32 = 0x56AA;
    pub(crate) const CLUSTER: u32 = 0x1F43_B675;
    pub(crate) const TIMESTAMP: u32 = 0xE7;
    pub(crate) const SIMPLE_BLOCK: u32 = 0xA3;
    /// The last packet of an Opus track, with its `DiscardPadding`.
    pub(crate) const BLOCK_GROUP: u32 = 0xA0;
    pub(crate) const BLOCK: u32 = 0xA1;
    pub(crate) const CUES: u32 = 0x1C53_BB6B;
    pub(crate) const CUE_POINT: u32 = 0xBB;
    pub(crate) const CUE_TIME: u32 = 0xB3;
    pub(crate) const CUE_TRACK_POSITIONS: u32 = 0xB7;
    pub(crate) const CUE_TRACK: u32 = 0xF7;
    pub(crate) const CUE_CLUSTER_POSITION: u32 = 0xF1;
    pub(crate) const TAGS: u32 = 0x1254_C367;
    pub(crate) const CHAPTERS: u32 = 0x1043_A770;
    pub(crate) const ATTACHMENTS: u32 = 0x1941_A469;
    /// Padding, allowed at any level.
    pub(crate) const VOID: u32 = 0xEC;
    /// A checksum of its parent, allowed at any level.
    pub(crate) const CRC_32: u32 = 0xBF;
}

/// The first four bytes of an EBML file: the EBML header's ID.
pub(crate) const MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

/// Whether `id` is a level 1 element: a child of the segment, which ends
/// a cluster of unknown size.
pub(crate) fn is_top_level(element: u32) -> bool {
    matches!(
        element,
        id::SEEK_HEAD
            | id::INFO
            | id::TRACKS
            | id::CLUSTER
            | id::CUES
            | id::TAGS
            | id::CHAPTERS
            | id::ATTACHMENTS
    )
}

/// The length of a variable-length integer from its first byte: the
/// number of leading zero bits plus one. `None` for a zero byte.
fn vint_len(first: u8) -> Option<usize> {
    (first != 0).then(|| first.leading_zeros() as usize + 1)
}

/// The variable-length integer at the start of `bytes`: its length and its
/// value without the marker. `None` when `bytes` is too short or starts
/// with a zero byte.
pub(crate) fn vint(bytes: &[u8]) -> Option<(usize, u64)> {
    let len = vint_len(*bytes.first()?)?;
    let bytes = bytes.get(..len)?;
    let mut value = u64::from(bytes[0]) & ((1_u64 << (8 - len)) - 1);
    for &byte in &bytes[1..] {
        value = (value << 8) | u64::from(byte);
    }
    Some((len, value))
}

/// The header of an element held in memory: its ID, its data size
/// (`None`: unknown), the length of the header.
pub(crate) fn element_header(bytes: &[u8]) -> Option<(u32, Option<u64>, usize)> {
    let (id_len, _) = vint(bytes)?;
    if id_len > 4 {
        return None;
    }
    let element = bytes[..id_len]
        .iter()
        .fold(0_u32, |value, &byte| (value << 8) | u32::from(byte));
    let (size_len, size) = vint(bytes.get(id_len..)?)?;
    let unknown = size == (1_u64 << (7 * size_len)) - 1;
    Some((element, (!unknown).then_some(size), id_len + size_len))
}

/// An element header read from a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Element {
    pub id: u32,
    /// Offset of the element's ID in the file.
    pub start: u64,
    /// Bytes of the ID and the size field.
    pub header_len: u64,
    /// Bytes of the size field alone.
    pub size_len: u64,
    /// The data size; `None` when it says "unknown".
    pub size: Option<u64>,
}

impl Element {
    /// Where its data starts.
    pub(crate) fn data_start(&self) -> u64 {
        self.start + self.header_len
    }

    /// Where it ends, when its size is known and the end can be
    /// represented. It may lie past the end of the file.
    pub(crate) fn end(&self) -> Option<u64> {
        self.data_start().checked_add(self.size?)
    }
}

/// What was found where an element header should start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ElementRead {
    /// A header; the element may still end past the end of the file.
    Element(Element),
    /// The file ends inside the header.
    Cut,
    /// A zero byte where the ID starts: space that was never written.
    Unwritten,
    /// An ID longer than 4 bytes, or a size field starting with a zero
    /// byte.
    Invalid,
}

/// Read the element header at `at` of a source `len` bytes long. Reads at
/// most 12 bytes.
pub(crate) fn read_element<R: Read + Seek>(
    source: &mut R,
    at: u64,
    len: u64,
) -> io::Result<ElementRead> {
    let available = len.saturating_sub(at);
    if available == 0 {
        return Ok(ElementRead::Cut);
    }
    let mut head = [0_u8; 12];
    let take = usize::try_from(available).map_or(head.len(), |left| left.min(head.len()));
    source.seek(SeekFrom::Start(at))?;
    source.read_exact(&mut head[..take])?;
    let head = &head[..take];
    let Some(id_len) = vint_len(head[0]) else {
        return Ok(ElementRead::Unwritten);
    };
    if id_len > 4 {
        return Ok(ElementRead::Invalid);
    }
    let Some(&first_size) = head.get(id_len) else {
        return Ok(ElementRead::Cut);
    };
    if vint_len(first_size).is_none() {
        return Ok(ElementRead::Invalid);
    }
    match element_header(head) {
        Some((id, size, header_len)) => Ok(ElementRead::Element(Element {
            id,
            start: at,
            header_len: header_len as u64,
            size_len: (header_len - id_len) as u64,
            size,
        })),
        None => Ok(ElementRead::Cut),
    }
}

/// A child element inside a master element held in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Child<'a> {
    pub id: u32,
    /// Offset of its ID in the parent's data.
    pub start: usize,
    /// Offset of its data in the parent's data.
    pub data_start: usize,
    /// Its data.
    pub data: &'a [u8],
}

impl Child<'_> {
    /// Offset just past it in the parent's data.
    pub(crate) fn end(&self) -> usize {
        self.data_start + self.data.len()
    }
}

/// The children of a master element whose data is `data`, in order. Every
/// child must have a known size and fit; `None` when one does not.
pub(crate) fn children(data: &[u8]) -> Option<Vec<Child<'_>>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let (element, size, header_len) = element_header(&data[at..])?;
        let start = at.checked_add(header_len)?;
        let end = start.checked_add(usize::try_from(size?).ok()?)?;
        out.push(Child {
            id: element,
            start: at,
            data_start: start,
            data: data.get(start..end)?,
        });
        at = end;
    }
    Some(out)
}

/// An unsigned integer element's value (0 to 8 bytes).
pub(crate) fn unsigned(data: &[u8]) -> Option<u64> {
    (data.len() <= 8).then(|| {
        data.iter()
            .fold(0_u64, |value, &byte| (value << 8) | u64::from(byte))
    })
}

/// Append element ID `element`, which carries its own length marker.
pub(crate) fn put_id(out: &mut Vec<u8>, element: u32) {
    let bytes = element.to_be_bytes();
    let skip = match element {
        0..=0xFF => 3,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 1,
        _ => 0,
    };
    out.extend_from_slice(&bytes[skip..]);
}

/// Largest data size an 8-byte size field can say: all ones is "unknown".
pub(crate) const MAX_SIZE: u64 = (1 << 56) - 2;

/// `size` as a size field of exactly `len` bytes (1 to 8), which must
/// hold it: `n` bytes hold values up to `2^(7n) - 2`.
fn size_field(size: u64, len: usize) -> Option<Vec<u8>> {
    if !(1..=8).contains(&len) || size >= (1_u64 << (7 * len)) - 1 {
        return None;
    }
    let marked = size | (1 << (7 * len));
    Some(marked.to_be_bytes()[8 - len..].to_vec())
}

/// `size` as an 8-byte size field, to replace an unknown size in place.
pub(crate) fn size_field_8(size: u64) -> Option<[u8; 8]> {
    let field = size_field(size, 8)?;
    field.try_into().ok()
}

/// Append `size` in its shortest size field.
fn put_size(out: &mut Vec<u8>, size: u64) {
    let len = (1..8)
        .find(|&len| size < (1_u64 << (7 * len)) - 1)
        .unwrap_or(8);
    if let Some(field) = size_field(size.min(MAX_SIZE), len) {
        out.extend_from_slice(&field);
    }
}

/// Append an element holding `data`.
pub(crate) fn binary(out: &mut Vec<u8>, element: u32, data: &[u8]) {
    put_id(out, element);
    put_size(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Append a master element whose children `body` writes.
pub(crate) fn master(out: &mut Vec<u8>, element: u32, body: impl FnOnce(&mut Vec<u8>)) {
    let mut inner = Vec::new();
    body(&mut inner);
    binary(out, element, &inner);
}

/// Append an unsigned integer element in its shortest form (at least one
/// byte).
pub(crate) fn uint(out: &mut Vec<u8>, element: u32, value: u64) {
    let bytes = value.to_be_bytes();
    let skip = (value.leading_zeros() / 8).min(7) as usize;
    binary(out, element, &bytes[skip..]);
}

/// Append an unsigned integer element of exactly 8 bytes.
pub(crate) fn uint8(out: &mut Vec<u8>, element: u32, value: u64) {
    binary(out, element, &value.to_be_bytes());
}

/// A `Void` element of exactly `total` bytes, header included. `None` for
/// 1 byte, which no element fits in.
pub(crate) fn void(total: usize) -> Option<Vec<u8>> {
    if total == 0 {
        return Some(Vec::new());
    }
    // The ID takes 1 byte; the size field is the shortest that can say
    // the data size left.
    let (len, data) = (1..=8).find_map(|len: usize| {
        let data = total.checked_sub(1 + len)?;
        size_field(data as u64, len).map(|_| (len, data))
    })?;
    let mut out = Vec::with_capacity(total);
    put_id(&mut out, id::VOID);
    out.extend_from_slice(&size_field(data as u64, len)?);
    out.resize(total, 0);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn numbers_and_headers_read_as_written() {
        assert_eq!(vint(&[0x81]), Some((1, 1)));
        assert_eq!(vint(&[0x40, 0x7F]), Some((2, 127)));
        assert_eq!(vint(&[0x01, 0xFF]), None, "cut short");
        assert_eq!(vint(&[0x00, 0x81]), None, "no marker in the first byte");
        assert_eq!(
            element_header(&[
                0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF
            ]),
            Some((id::CLUSTER, None, 12))
        );
        assert_eq!(element_header(&[0xEC, 0xFF]), Some((id::VOID, None, 2)));
        assert_eq!(
            element_header(&[0xEC, 0x82, 0, 0]),
            Some((id::VOID, Some(2), 2))
        );
        // A 5-byte ID is not an element.
        assert_eq!(element_header(&[0x08, 0, 0, 0, 0, 0x80]), None);
    }

    #[test]
    fn element_reads_tell_cut_blank_and_invalid_apart() {
        let read =
            |bytes: &[u8]| read_element(&mut Cursor::new(bytes), 0, bytes.len() as u64).unwrap();
        assert_eq!(read(&[]), ElementRead::Cut);
        assert_eq!(read(&[0x1F, 0x43]), ElementRead::Cut);
        assert_eq!(
            read(&[0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF]),
            ElementRead::Cut
        );
        assert_eq!(read(&[0, 0, 0, 0]), ElementRead::Unwritten);
        assert_eq!(read(&[0x08, 0, 0, 0, 0]), ElementRead::Invalid);
        assert_eq!(read(&[0xEC, 0x00, 0x81]), ElementRead::Invalid);
        let ElementRead::Element(element) = read(&[0xA3, 0x84, 0x81, 0, 0, 0x80]) else {
            panic!("an element");
        };
        assert_eq!(
            (
                element.id,
                element.header_len,
                element.size_len,
                element.size
            ),
            (id::SIMPLE_BLOCK, 2, 1, Some(4))
        );
        assert_eq!((element.data_start(), element.end()), (2, Some(6)));
    }

    #[test]
    fn written_elements_have_their_exact_lengths() {
        for total in [0, 2, 3, 11, 21, 128, 129, 130, 20_000] {
            let padding = void(total).unwrap();
            assert_eq!(padding.len(), total, "{total}");
            if total > 0 {
                let (element, size, header) = element_header(&padding).unwrap();
                assert_eq!(
                    (element, usize::try_from(size.unwrap()).unwrap() + header),
                    (id::VOID, total)
                );
            }
        }
        assert_eq!(void(1), None);
        assert_eq!(size_field_8(5), Some([0x01, 0, 0, 0, 0, 0, 0, 5]));
        assert_eq!(size_field_8(MAX_SIZE + 1), None);
        let mut out = Vec::new();
        uint(&mut out, id::TRACK_NUMBER, 1_000_000);
        assert_eq!(out, [0xD7, 0x83, 0x0F, 0x42, 0x40]);
        let found = children(&out).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(unsigned(found[0].data), Some(1_000_000));
        assert_eq!(children(&[0xD7, 0x85, 0]), None, "runs past its parent");
    }
}
