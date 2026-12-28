//! Bits written most significant first, as H.264 and HEVC headers are, and
//! the NAL units they make.

/// Writes a raw byte sequence payload.
#[derive(Debug, Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bits: usize,
}

/// A NAL unit behind a 4-byte start code, with emulation prevention bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nal {
    /// The bytes; the last one is filled up with zero bits.
    pub bytes: Vec<u8>,
    /// How many bits of [`Self::bytes`] are written.
    pub bit_length: usize,
}

impl BitWriter {
    /// One flag.
    pub fn flag(&mut self, value: bool) {
        if self.bits.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if value {
            if let Some(last) = self.bytes.last_mut() {
                *last |= 0x80 >> (self.bits % 8);
            }
        }
        self.bits += 1;
    }

    /// `u(count)`: the low `count` bits of `value`.
    pub fn u(&mut self, count: u32, value: u32) {
        for bit in (0..count).rev() {
            self.flag((value >> bit) & 1 == 1);
        }
    }

    /// `ue(v)`: an unsigned Exp-Golomb code.
    pub fn ue(&mut self, value: u32) {
        let code = u64::from(value) + 1;
        let length = 64 - code.leading_zeros();
        for _ in 1..length {
            self.flag(false);
        }
        for bit in (0..length).rev() {
            self.flag((code >> bit) & 1 == 1);
        }
    }

    /// `se(v)`: a signed Exp-Golomb code.
    pub fn se(&mut self, value: i32) {
        let magnitude = value.unsigned_abs() * 2;
        self.ue(if value > 0 { magnitude - 1 } else { magnitude });
    }

    /// A one bit, then zero bits up to a whole byte: the trailing bits of a
    /// parameter set, and the alignment that ends an HEVC slice header.
    pub fn trailing(&mut self) {
        self.flag(true);
        while !self.bits.is_multiple_of(8) {
            self.flag(false);
        }
    }

    /// Whole bytes, on a byte boundary: samples written as they are.
    #[cfg(test)]
    pub fn raw(&mut self, bytes: &[u8]) {
        assert!(self.bits.is_multiple_of(8));
        self.bytes.extend_from_slice(bytes);
        self.bits += bytes.len() * 8;
    }

    /// The same bit up to a whole byte.
    #[cfg(test)]
    pub fn fill_byte(&mut self, value: bool) {
        while !self.bits.is_multiple_of(8) {
            self.flag(value);
        }
    }

    /// The NAL unit with `header` and this payload.
    pub fn nal(self, header: &[u8]) -> Nal {
        let unused = self.bytes.len() * 8 - self.bits;
        let mut bytes = Vec::with_capacity(self.bytes.len() + 8);
        bytes.extend_from_slice(&[0, 0, 0, 1]);
        bytes.extend_from_slice(header);
        let mut zeros = 0;
        for byte in self.bytes {
            if zeros == 2 && byte <= 3 {
                bytes.push(3);
                zeros = 0;
            }
            bytes.push(byte);
            zeros = if byte == 0 { zeros + 1 } else { 0 };
        }
        let bit_length = bytes.len() * 8 - unused;
        Nal { bytes, bit_length }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::bitstream::{remove_emulation_prevention, split_annex_b};

    use super::*;

    fn written(write: impl Fn(&mut BitWriter)) -> (Vec<u8>, usize) {
        let mut writer = BitWriter::default();
        write(&mut writer);
        (writer.bytes, writer.bits)
    }

    #[test]
    fn exp_golomb_codes_follow_the_table_of_h264_9_1() {
        for (value, bits, length) in [
            (0, 0b1, 1),
            (1, 0b010, 3),
            (2, 0b011, 3),
            (3, 0b0_0100, 5),
            (7, 0b000_1000, 7),
        ] {
            let (bytes, count) = written(|writer| writer.ue(value));
            assert_eq!(count, length, "{value}");
            assert_eq!(u32::from(bytes[0]) >> (8 - length), bits, "{value}");
        }
        for (signed, unsigned) in [(0, 0), (1, 1), (-1, 2), (2, 3), (-2, 4), (-26, 52)] {
            assert_eq!(
                written(|writer| writer.se(signed)),
                written(|writer| writer.ue(unsigned))
            );
        }
        let (bytes, count) = written(|writer| writer.ue(u32::MAX));
        assert_eq!((bytes.len(), count), (9, 65));
    }

    #[test]
    fn start_codes_inside_a_payload_are_broken_up_and_counted() {
        let mut writer = BitWriter::default();
        writer.u(24, 0);
        writer.u(24, 1);
        writer.u(4, 0xF);
        let nal = writer.nal(&[0x67]);
        assert_eq!(
            nal.bytes,
            [0, 0, 0, 1, 0x67, 0, 0, 3, 0, 0, 3, 0, 1, 0xF0],
            "one byte before each third byte of 3 or less"
        );
        assert_eq!(nal.bit_length, nal.bytes.len() * 8 - 4);
        let units = split_annex_b(&nal.bytes).unwrap();
        assert_eq!(
            remove_emulation_prevention(&units[0][1..]),
            [0, 0, 0, 0, 0, 1, 0xF0]
        );
    }

    #[test]
    fn trailing_bits_fill_the_byte_up() {
        assert_eq!(written(BitWriter::trailing), (vec![0x80], 8));
        let seven = |writer: &mut BitWriter| {
            writer.u(7, 0);
            writer.trailing();
        };
        assert_eq!(written(seven), (vec![0x01], 8));
    }
}
