//! ISO BMFF (ISO/IEC 14496-12) box serialization helpers.

use std::io::{self, Write};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Append the header of an `mdat` box holding `payload_len` bytes. Uses
/// the 64-bit `largesize` form when the box would not fit in 32 bits.
pub(crate) fn put_mdat_header(out: &mut Vec<u8>, payload_len: u64) {
    if let Ok(size) = u32::try_from(payload_len + 8) {
        out.put_u32(size);
        out.extend_from_slice(b"mdat");
    } else {
        out.put_u32(1);
        out.extend_from_slice(b"mdat");
        out.put_u64(payload_len + 16);
    }
}

/// Samples shorter than this are copied behind the fragment header and
/// written with it; longer ones are written from their own buffers. A
/// write call costs more than copying a few kilobytes.
pub(crate) const COALESCE_BELOW: usize = 4 << 10;

/// Write a fragment: `head` (its `moof` and `mdat` header), then the
/// payload of its `mdat`, `samples` in order. Small samples join the
/// buffered bytes, so a fragment takes one write call plus one per large
/// sample, and large samples are never copied. `head` is left empty, with
/// its capacity, for the next fragment; `written` counts the bytes that
/// reached `sink`, also when a write fails.
pub(crate) fn write_fragment<'a>(
    sink: &mut impl Write,
    head: &mut Vec<u8>,
    samples: impl IntoIterator<Item = &'a [u8]>,
    written: &mut u64,
) -> io::Result<()> {
    fn put(sink: &mut impl Write, bytes: &[u8], written: &mut u64) -> io::Result<()> {
        sink.write_all(bytes)?;
        *written += bytes.len() as u64;
        Ok(())
    }
    for sample in samples {
        if sample.len() < COALESCE_BELOW {
            head.extend_from_slice(sample);
            continue;
        }
        if !head.is_empty() {
            put(sink, head, written)?;
            head.clear();
        }
        put(sink, sample, written)?;
    }
    if !head.is_empty() {
        put(sink, head, written)?;
        head.clear();
    }
    Ok(())
}

/// Seconds from the MP4 epoch, 1904-01-01 UTC, to the Unix epoch.
const MP4_EPOCH_TO_UNIX: u64 = 2_082_844_800;

/// `time` as the creation and modification times of `mvhd`, `tkhd` and
/// `mdhd` count it: whole seconds since 1904-01-01 UTC. 0, "unknown",
/// when there is no time or it is before 1970.
pub(crate) fn mp4_time(time: Option<SystemTime>) -> u64 {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs() + MP4_EPOCH_TO_UNIX)
}

/// [`mp4_time`] for the 32-bit field of a version 0 box: 0 ("unknown")
/// from February 2040, which the field cannot hold.
pub(crate) fn mp4_time_32(time: Option<SystemTime>) -> u32 {
    u32::try_from(mp4_time(time)).unwrap_or(0)
}

/// The unity transformation matrix of `mvhd` and `tkhd`.
pub(crate) fn put_unity_matrix(out: &mut Vec<u8>) {
    for value in [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000_u32] {
        out.put_u32(value);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn creation_times_count_seconds_from_1904() {
        assert_eq!(mp4_time(None), 0);
        assert_eq!(mp4_time(Some(UNIX_EPOCH)), 2_082_844_800);
        // 2026-12-22 00:00:00 UTC.
        let day = UNIX_EPOCH + Duration::from_hours(499_416);
        assert_eq!(mp4_time(Some(day)), 3_880_742_400);
        assert_eq!(mp4_time_32(Some(day)), 3_880_742_400);
        assert_eq!(mp4_time(Some(UNIX_EPOCH - Duration::from_secs(1))), 0);
        // 2040-02-06 06:28:16 UTC no longer fits 32 bits.
        let late = UNIX_EPOCH + Duration::from_secs(u64::from(u32::MAX) + 1 - 2_082_844_800);
        assert_eq!(mp4_time(Some(late)), 1 << 32);
        assert_eq!(mp4_time_32(Some(late)), 0);
    }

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
        let mut small = vec![7];
        put_mdat_header(&mut small, 100);
        assert_eq!(small, vec![7, 0, 0, 0, 108, b'm', b'd', b'a', b't']);
        let mut large = Vec::new();
        put_mdat_header(&mut large, u64::from(u32::MAX));
        assert_eq!(&large[..8], &[0, 0, 0, 1, b'm', b'd', b'a', b't']);
        assert_eq!(&large[8..], &(u64::from(u32::MAX) + 16).to_be_bytes());
    }

    /// Counts its write calls.
    #[derive(Default)]
    struct Calls {
        data: Vec<u8>,
        calls: Vec<usize>,
    }

    impl Write for Calls {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.data.extend_from_slice(buf);
            self.calls.push(buf.len());
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn small_samples_join_the_header_and_large_ones_go_out_alone() {
        let large = vec![2; COALESCE_BELOW];
        let samples: [&[u8]; 5] = [&[1; 10], &[1; 20], &large, &[3; 5], &large];
        let mut sink = Calls::default();
        let mut head = b"moofmdat".to_vec();
        let mut written = 0;
        write_fragment(&mut sink, &mut head, samples, &mut written).unwrap();
        assert_eq!(
            sink.calls,
            [8 + 30, COALESCE_BELOW, 5, COALESCE_BELOW],
            "header with the small samples before the first large one, then each large one, \
             small ones between them joined"
        );
        let expected: Vec<u8> = [&b"moofmdat"[..]]
            .into_iter()
            .chain(samples)
            .flatten()
            .copied()
            .collect();
        assert_eq!(sink.data, expected);
        assert_eq!(written, expected.len() as u64);
        assert_eq!(head, b"", "the header buffer is left empty");

        // Only small samples: one call.
        let mut sink = Calls::default();
        let mut head = b"moof".to_vec();
        let samples: [&[u8]; 2] = [&[1; 3], &[2; 4]];
        write_fragment(&mut sink, &mut head, samples, &mut written).unwrap();
        assert_eq!(sink.calls, [11]);
    }

    /// Fails every write after `ok` bytes.
    struct Full {
        ok: usize,
    }

    impl Write for Full {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() > self.ok {
                return Err(io::Error::other("disk full"));
            }
            self.ok -= buf.len();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_write_counts_only_what_went_out() {
        let large = vec![2; COALESCE_BELOW];
        let mut head = b"moofmdat".to_vec();
        let mut written = 0;
        let samples: [&[u8]; 2] = [&large, &large];
        let result = write_fragment(
            &mut Full {
                ok: 8 + COALESCE_BELOW,
            },
            &mut head,
            samples,
            &mut written,
        );
        assert!(result.is_err());
        assert_eq!(written, 8 + COALESCE_BELOW as u64);
    }
}
