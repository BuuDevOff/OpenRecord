//! ISO BMFF (ISO/IEC 14496-12) box serialization helpers.

/// Big-endian writers for the integer fields of a box body.
pub(crate) trait Put {
    fn put_u8(&mut self, value: u8);
    fn put_u16(&mut self, value: u16);
    fn put_u32(&mut self, value: u32);
    fn put_u64(&mut self, value: u64);
    fn put_i32(&mut self, value: i32);
}

impl Put for Vec<u8> {
    fn put_u8(&mut self, value: u8) {
        self.push(value);
    }

    fn put_u16(&mut self, value: u16) {
        self.extend_from_slice(&value.to_be_bytes());
    }

    fn put_u32(&mut self, value: u32) {
        self.extend_from_slice(&value.to_be_bytes());
    }

    fn put_u64(&mut self, value: u64) {
        self.extend_from_slice(&value.to_be_bytes());
    }

    fn put_i32(&mut self, value: i32) {
        self.extend_from_slice(&value.to_be_bytes());
    }
}

/// Append a box of type `kind` whose body `body` writes, then patch its
/// 32-bit size. Only used for metadata boxes, which stay far below 4 GiB.
pub(crate) fn write_box(out: &mut Vec<u8>, kind: [u8; 4], body: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&kind);
    body(out);
    let size = u32::try_from(out.len() - start).expect("metadata box larger than 4 GiB");
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

/// Append a full box: a box whose body starts with a version byte and
/// 24 bits of flags.
pub(crate) fn write_full_box(
    out: &mut Vec<u8>,
    kind: [u8; 4],
    version: u8,
    flags: u32,
    body: impl FnOnce(&mut Vec<u8>),
) {
    write_box(out, kind, |out| {
        out.put_u8(version);
        out.extend_from_slice(&flags.to_be_bytes()[1..]);
        body(out);
    });
}

/// Header of an `mdat` box holding `payload_len` bytes. Uses the 64-bit
/// `largesize` form when the box would not fit in 32 bits.
pub(crate) fn mdat_header(payload_len: u64) -> Vec<u8> {
    let mut header = Vec::with_capacity(16);
    if let Ok(size) = u32::try_from(payload_len + 8) {
        header.put_u32(size);
        header.extend_from_slice(b"mdat");
    } else {
        header.put_u32(1);
        header.extend_from_slice(b"mdat");
        header.put_u64(payload_len + 16);
    }
    header
}

/// The unity transformation matrix of `mvhd` and `tkhd`.
pub(crate) fn put_unity_matrix(out: &mut Vec<u8>) {
    for value in [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000_u32] {
        out.put_u32(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_carry_their_size_and_type() {
        let mut out = Vec::new();
        write_box(&mut out, *b"test", |out| out.put_u16(0xBEEF));
        assert_eq!(out, vec![0, 0, 0, 10, b't', b'e', b's', b't', 0xBE, 0xEF]);
    }

    #[test]
    fn full_boxes_carry_version_and_flags() {
        let mut out = Vec::new();
        write_full_box(&mut out, *b"full", 1, 0x00_0A_0B_0C, |_| {});
        assert_eq!(&out[..4], &[0, 0, 0, 12]);
        assert_eq!(&out[8..], &[1, 0x0A, 0x0B, 0x0C]);
    }

    #[test]
    fn nested_boxes_patch_every_size() {
        let mut out = Vec::new();
        write_box(&mut out, *b"outr", |out| {
            write_box(out, *b"innr", |out| out.put_u32(7));
        });
        assert_eq!(&out[..4], &[0, 0, 0, 20]);
        assert_eq!(&out[8..12], &[0, 0, 0, 12]);
    }

    #[test]
    fn mdat_switches_to_largesize_beyond_32_bits() {
        assert_eq!(mdat_header(100), vec![0, 0, 0, 108, b'm', b'd', b'a', b't']);
        let large = mdat_header(u64::from(u32::MAX));
        assert_eq!(&large[..8], &[0, 0, 0, 1, b'm', b'd', b'a', b't']);
        assert_eq!(&large[8..], &(u64::from(u32::MAX) + 16).to_be_bytes());
    }
}
