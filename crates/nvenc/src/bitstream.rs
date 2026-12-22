//! H.264 and HEVC bitstream helpers of the NVENC readout.
//!
//! Annex B splitting, parameter-set parsing and the `avcC` and `hvcC`
//! records are shared with the other H.264 and HEVC backends in
//! [`openrecord_media_core::bitstream`] and re-exported here. This module
//! adds the one-pass conversion of Annex B to 4-byte NAL unit lengths
//! (ADR-0051), which writes into a reusable [`BytesMut`] arena.

use bytes::{BufMut, BytesMut};
pub use openrecord_media_core::bitstream::*;

/// The most bytes [`annex_b_to_length_prefixed`] appends for `len` bytes
/// of Annex B: a NAL unit has at least one byte and a start code of at
/// least three, which becomes a 4-byte length, so the data grows by at
/// most a quarter.
#[must_use]
pub fn length_prefixed_bound(len: usize) -> usize {
    len + len / 4 + 4
}

/// Append the NAL units of the Annex B access unit `data` to `out`, each
/// behind its length as a 4-byte big-endian number (ISO/IEC 14496-15), in
/// one pass. Every NAL unit is kept, in order; zero bytes before a start
/// code belong to no NAL unit and are left out, as in [`split_annex_b`].
/// With [`length_prefixed_bound`] bytes of spare capacity, `out` never
/// grows. On an error `out` is left as it was.
///
/// # Errors
///
/// [`BitstreamError::NoStartCode`] when `data` does not start with a start
/// code (after zero bytes), [`BitstreamError::EmptyNalUnit`] when a start
/// code is followed by no NAL unit.
pub fn annex_b_to_length_prefixed(data: &[u8], out: &mut BytesMut) -> Result<(), BitstreamError> {
    let first = find_start_code(data, 0)
        .filter(|&first| data[..first].iter().all(|&byte| byte == 0))
        .ok_or(BitstreamError::NoStartCode)?;
    let restore = out.len();
    let mut start = first + 3;
    loop {
        let next = find_start_code(data, start);
        let mut end = next.unwrap_or(data.len());
        while end > start && data[end - 1] == 0 {
            end -= 1;
        }
        let Some(len) = u32::try_from(end - start).ok().filter(|&len| len > 0) else {
            out.truncate(restore);
            return Err(BitstreamError::EmptyNalUnit);
        };
        out.put_u32(len);
        out.extend_from_slice(&data[start..end]);
        match next {
            Some(position) => start = position + 3,
            None => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A xorshift generator, for reproducible random streams.
    struct Random(u32);

    impl Random {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }

        fn below(&mut self, bound: usize) -> usize {
            usize::try_from(self.next()).unwrap() % bound
        }

        /// A byte that is 0 or 1 most of the time, so start codes and
        /// near misses are common.
        fn byte(&mut self) -> u8 {
            [0, 0, 0, 1, 2, 3, 0x65, 0xFF][self.below(8)]
        }
    }

    /// Random Annex B access units: their units behind 3- or 4-byte start
    /// codes, some followed by zero bytes.
    fn random_access_unit(random: &mut Random) -> (Vec<u8>, Vec<Vec<u8>>) {
        let mut data = Vec::new();
        let mut units = Vec::new();
        for _ in 0..=random.below(6) {
            let mut unit: Vec<u8> = (0..=random.below(40)).map(|_| random.byte()).collect();
            // A NAL unit never ends with a zero byte, and holds no start
            // code (emulation prevention).
            *unit.last_mut().unwrap() |= 0x80;
            let mut zeros = 0;
            for byte in &mut unit {
                if zeros >= 2 && *byte <= 3 {
                    *byte = 0x80;
                }
                zeros = if *byte == 0 { zeros + 1 } else { 0 };
            }
            if random.below(2) == 0 {
                data.push(0);
            }
            data.extend_from_slice(&[0, 0, 1]);
            data.extend_from_slice(&unit);
            data.extend(std::iter::repeat_n(0, random.below(3)));
            units.push(unit);
        }
        (data, units)
    }

    #[test]
    fn annex_b_becomes_length_prefixed_units_in_one_pass() {
        let mut random = Random(0x9E37_79B9);
        let mut out = BytesMut::new();
        for _ in 0..2_000 {
            let (data, units) = random_access_unit(&mut random);
            assert_eq!(split_annex_b(&data).unwrap(), units);
            out.clear();
            out.reserve(length_prefixed_bound(data.len()));
            let capacity = out.capacity();
            annex_b_to_length_prefixed(&data, &mut out).unwrap();
            assert_eq!(out.capacity(), capacity, "the bound is enough");
            let split = split_length_prefixed(&out).unwrap();
            assert_eq!(split, units, "{data:?}");
        }
    }

    #[test]
    fn the_bound_holds_for_the_smallest_units() {
        let data: Vec<u8> = std::iter::repeat_n([0, 0, 1, 0x65], 1_000)
            .flatten()
            .collect();
        let mut out = BytesMut::new();
        annex_b_to_length_prefixed(&data, &mut out).unwrap();
        assert_eq!(out.len(), 5_000);
        assert!(out.len() <= length_prefixed_bound(data.len()));
    }

    #[test]
    fn a_failed_conversion_leaves_the_output_as_it_was() {
        for (data, error) in [
            (&[0x65, 1][..], BitstreamError::NoStartCode),
            (&[5, 0, 0, 1, 0x65], BitstreamError::NoStartCode),
            (&[0, 0, 1, 0x65, 1, 0, 0, 1], BitstreamError::EmptyNalUnit),
            (
                &[0, 0, 1, 0x65, 0, 0, 0, 1, 0, 0, 1, 0x41],
                BitstreamError::EmptyNalUnit,
            ),
        ] {
            let mut out = BytesMut::from(&[7, 7][..]);
            assert_eq!(annex_b_to_length_prefixed(data, &mut out), Err(error));
            assert_eq!(&out[..], &[7, 7]);
        }
    }
}
