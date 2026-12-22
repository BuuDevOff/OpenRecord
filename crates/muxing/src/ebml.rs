//! EBML (RFC 8794) serialization helpers and the Matroska element IDs the
//! Matroska and WebM writer uses (ADR-0070).
//!
//! An element is its ID (1 to 4 bytes, length marker included), its data
//! size as a variable-length integer, then its data. A size whose value
//! bits are all ones means "unknown": such an element runs until an
//! element that cannot be its child.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The EBML header and its children.
pub(crate) const EBML: u32 = 0x1A45_DFA3;
pub(crate) const EBML_VERSION: u32 = 0x4286;
pub(crate) const EBML_READ_VERSION: u32 = 0x42F7;
pub(crate) const EBML_MAX_ID_LENGTH: u32 = 0x42F2;
pub(crate) const EBML_MAX_SIZE_LENGTH: u32 = 0x42F3;
pub(crate) const DOC_TYPE: u32 = 0x4282;
pub(crate) const DOC_TYPE_VERSION: u32 = 0x4287;
pub(crate) const DOC_TYPE_READ_VERSION: u32 = 0x4285;
/// Padding, allowed at any level.
pub(crate) const VOID: u32 = 0xEC;

pub(crate) const SEGMENT: u32 = 0x1853_8067;
pub(crate) const SEEK_HEAD: u32 = 0x114D_9B74;
pub(crate) const SEEK: u32 = 0x4DBB;
pub(crate) const SEEK_ID: u32 = 0x53AB;
pub(crate) const SEEK_POSITION: u32 = 0x53AC;

pub(crate) const INFO: u32 = 0x1549_A966;
pub(crate) const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
pub(crate) const DURATION: u32 = 0x4489;
pub(crate) const DATE_UTC: u32 = 0x4461;
pub(crate) const MUXING_APP: u32 = 0x4D80;
pub(crate) const WRITING_APP: u32 = 0x5741;

pub(crate) const TRACKS: u32 = 0x1654_AE6B;
pub(crate) const TRACK_ENTRY: u32 = 0xAE;
pub(crate) const TRACK_NUMBER: u32 = 0xD7;
pub(crate) const TRACK_UID: u32 = 0x73C5;
pub(crate) const TRACK_TYPE: u32 = 0x83;
pub(crate) const FLAG_DEFAULT: u32 = 0x88;
pub(crate) const FLAG_LACING: u32 = 0x9C;
pub(crate) const DEFAULT_DURATION: u32 = 0x23_E383;
pub(crate) const NAME: u32 = 0x536E;
pub(crate) const LANGUAGE: u32 = 0x22_B59C;
pub(crate) const CODEC_ID: u32 = 0x86;
pub(crate) const CODEC_PRIVATE: u32 = 0x63A2;
pub(crate) const CODEC_DELAY: u32 = 0x56AA;
pub(crate) const SEEK_PRE_ROLL: u32 = 0x56BB;
pub(crate) const VIDEO: u32 = 0xE0;
pub(crate) const PIXEL_WIDTH: u32 = 0xB0;
pub(crate) const PIXEL_HEIGHT: u32 = 0xBA;
pub(crate) const COLOUR: u32 = 0x55B0;
pub(crate) const MATRIX_COEFFICIENTS: u32 = 0x55B1;
pub(crate) const RANGE: u32 = 0x55B9;
pub(crate) const TRANSFER_CHARACTERISTICS: u32 = 0x55BA;
pub(crate) const PRIMARIES: u32 = 0x55BB;
pub(crate) const AUDIO: u32 = 0xE1;
pub(crate) const SAMPLING_FREQUENCY: u32 = 0xB5;
pub(crate) const CHANNELS: u32 = 0x9F;
pub(crate) const BIT_DEPTH: u32 = 0x6264;

pub(crate) const CLUSTER: u32 = 0x1F43_B675;
pub(crate) const TIMESTAMP: u32 = 0xE7;
pub(crate) const SIMPLE_BLOCK: u32 = 0xA3;
pub(crate) const BLOCK_GROUP: u32 = 0xA0;
pub(crate) const BLOCK: u32 = 0xA1;
pub(crate) const DISCARD_PADDING: u32 = 0x75A2;

pub(crate) const CUES: u32 = 0x1C53_BB6B;
pub(crate) const CUE_POINT: u32 = 0xBB;
pub(crate) const CUE_TIME: u32 = 0xB3;
pub(crate) const CUE_TRACK_POSITIONS: u32 = 0xB7;
pub(crate) const CUE_TRACK: u32 = 0xF7;
pub(crate) const CUE_CLUSTER_POSITION: u32 = 0xF1;

/// The 8-byte size that says "unknown": a length marker in the first
/// byte, every value bit set.
pub(crate) const UNKNOWN_SIZE: [u8; 8] = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

/// Largest data size an 8-byte size can say (all ones is "unknown").
pub(crate) const MAX_SIZE: u64 = (1 << 56) - 2;

/// Append element ID `id`, which carries its own length marker.
pub(crate) fn put_id(out: &mut Vec<u8>, id: u32) {
    let bytes = id.to_be_bytes();
    let skip = match id {
        0..=0xFF => 3,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 1,
        _ => 0,
    };
    out.extend_from_slice(&bytes[skip..]);
}

/// Bytes the shortest size field for `size` takes: `n` bytes hold values
/// up to `2^(7n) - 2`, as all ones is reserved for "unknown".
pub(crate) fn size_len(size: u64) -> usize {
    (1..8).find(|n| size < (1 << (7 * n)) - 1).unwrap_or(8)
}

/// Append `size` as a size field of exactly `len` bytes (1 to 8). The
/// caller makes sure it fits.
pub(crate) fn put_size_as(out: &mut Vec<u8>, size: u64, len: usize) {
    let marked = size | (1 << (7 * len));
    out.extend_from_slice(&marked.to_be_bytes()[8 - len..]);
}

/// Append `size` in its shortest size field.
pub(crate) fn put_size(out: &mut Vec<u8>, size: u64) {
    put_size_as(out, size, size_len(size));
}

/// `size` as an 8-byte size field, to rewrite an unknown size once it is
/// known.
pub(crate) fn size_field_8(size: u64) -> [u8; 8] {
    let mut out = Vec::with_capacity(8);
    put_size_as(&mut out, size.min(MAX_SIZE), 8);
    let mut field = [0; 8];
    field.copy_from_slice(&out);
    field
}

/// Append a master element whose children `body` writes.
pub(crate) fn master(out: &mut Vec<u8>, id: u32, body: impl FnOnce(&mut Vec<u8>)) {
    let mut inner = Vec::new();
    body(&mut inner);
    binary(out, id, &inner);
}

/// Append an element holding `data` as it is.
pub(crate) fn binary(out: &mut Vec<u8>, id: u32, data: &[u8]) {
    put_id(out, id);
    put_size(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Append an unsigned integer element in its shortest form (at least one
/// byte).
pub(crate) fn uint(out: &mut Vec<u8>, id: u32, value: u64) {
    let bytes = value.to_be_bytes();
    let skip = (value.leading_zeros() / 8).min(7) as usize;
    binary(out, id, &bytes[skip..]);
}

/// Append an unsigned integer element of exactly 8 bytes, so it can be
/// rewritten in place.
pub(crate) fn uint8(out: &mut Vec<u8>, id: u32, value: u64) {
    binary(out, id, &value.to_be_bytes());
}

/// Append an 8-byte float element.
pub(crate) fn float(out: &mut Vec<u8>, id: u32, value: f64) {
    binary(out, id, &value.to_be_bytes());
}

/// Append a string element (ASCII or UTF-8, no terminator).
pub(crate) fn string(out: &mut Vec<u8>, id: u32, value: &str) {
    binary(out, id, value.as_bytes());
}

/// Seconds from the Unix epoch to Matroska's, 2001-01-01 UTC.
const MATROSKA_EPOCH_SECONDS: u64 = 978_307_200;

fn matroska_epoch() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(MATROSKA_EPOCH_SECONDS)
}

/// `time` as a `DateUTC` element holds it: nanoseconds since 2001-01-01
/// UTC, negative before; `None` beyond what 64 bits hold (292 years).
pub(crate) fn date_utc(time: SystemTime) -> Option<i64> {
    match time.duration_since(matroska_epoch()) {
        Ok(after) => i64::try_from(after.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos())
            .ok()
            .map(|nanos| -nanos),
    }
}

/// The time a `DateUTC` element's `nanos` say.
pub(crate) fn time_of_date_utc(nanos: i64) -> Option<SystemTime> {
    let offset = Duration::from_nanos(nanos.unsigned_abs());
    if nanos >= 0 {
        matroska_epoch().checked_add(offset)
    } else {
        matroska_epoch().checked_sub(offset)
    }
}

/// Append a `Void` element of exactly `total` bytes, header included
/// (`total` >= 2).
pub(crate) fn void(out: &mut Vec<u8>, total: usize) {
    debug_assert!(total >= 2, "a Void element takes at least 2 bytes");
    // The ID takes 1 byte; the size field is the shortest that leaves a
    // data size it can say.
    let len = (1..=8)
        .find(|&len| total > len && size_len((total - 1 - len) as u64) <= len)
        .unwrap_or(1);
    let data = total.saturating_sub(1 + len);
    put_id(out, VOID);
    put_size_as(out, data as u64, len);
    out.resize(out.len() + data, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_count_nanoseconds_from_2001() {
        let epoch = UNIX_EPOCH + Duration::from_hours(271_752);
        assert_eq!(date_utc(epoch), Some(0));
        assert_eq!(date_utc(UNIX_EPOCH), Some(-978_307_200_000_000_000));
        // 2026-12-22 00:00:00.5 UTC.
        let day = UNIX_EPOCH + Duration::from_millis(1_797_897_600_500);
        let nanos = date_utc(day).unwrap();
        assert_eq!(nanos, 819_590_400_500_000_000);
        assert_eq!(time_of_date_utc(nanos), Some(day));
        assert_eq!(time_of_date_utc(-978_307_200_000_000_000), Some(UNIX_EPOCH));
    }

    #[test]
    fn ids_keep_their_length_marker() {
        for (id, bytes) in [
            (VOID, &[0xEC][..]),
            (SEEK, &[0x4D, 0xBB]),
            (TIMESTAMP_SCALE, &[0x2A, 0xD7, 0xB1]),
            (CLUSTER, &[0x1F, 0x43, 0xB6, 0x75]),
        ] {
            let mut out = Vec::new();
            put_id(&mut out, id);
            assert_eq!(out, bytes, "{id:#X}");
        }
    }

    #[test]
    fn sizes_avoid_the_reserved_all_ones_value() {
        let field = |size| {
            let mut out = Vec::new();
            put_size(&mut out, size);
            out
        };
        assert_eq!(field(0), [0x80]);
        assert_eq!(field(126), [0xFE]);
        // 127 in one byte would be 0xFF, "unknown".
        assert_eq!(field(127), [0x40, 0x7F]);
        assert_eq!(field(16_382), [0x7F, 0xFE]);
        assert_eq!(field(16_383), [0x20, 0x3F, 0xFF]);
        assert_eq!(size_len((1 << 21) - 2), 3);
        assert_eq!(size_len((1 << 21) - 1), 4);
        assert_eq!(size_len(MAX_SIZE), 8);
        assert_eq!(size_field_8(5), [0x01, 0, 0, 0, 0, 0, 0, 5]);
        assert_ne!(size_field_8(u64::MAX), UNKNOWN_SIZE);
    }

    #[test]
    fn integers_use_the_shortest_form() {
        let element = |value| {
            let mut out = Vec::new();
            uint(&mut out, TRACK_NUMBER, value);
            out
        };
        assert_eq!(element(0), [0xD7, 0x81, 0]);
        assert_eq!(element(1), [0xD7, 0x81, 1]);
        assert_eq!(element(1_000_000), [0xD7, 0x83, 0x0F, 0x42, 0x40]);
        assert_eq!(element(u64::MAX).len(), 10);
    }

    #[test]
    fn voids_fill_exactly_the_room_they_are_given() {
        for total in [2, 3, 11, 21, 128, 129, 130, 20_000] {
            let mut out = Vec::new();
            void(&mut out, total);
            assert_eq!(out.len(), total, "{total}");
            assert_eq!(out[0], 0xEC);
        }
    }
}
