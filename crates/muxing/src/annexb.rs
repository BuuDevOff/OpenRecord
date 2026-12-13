//! H.264 and HEVC samples for ISO BMFF (ISO/IEC 14496-15): MP4 samples
//! store each NAL unit behind a 4-byte big-endian length. Packets that
//! already have 4-byte lengths are stored as they arrive, without a copy;
//! Annex B packets are converted (ADR-0051).
//!
//! `avc1` and `hvc1` sample entries keep the parameter sets in the
//! configuration record only. Parameter sets found in a packet are checked
//! byte for byte against the record and left out of the sample: a
//! different one would change how the stream decodes, so it is an error,
//! never dropped silently.

use std::ops::Range;

use bytes::Bytes;
use openrecord_application::ports::encoding::PacketFraming;

/// Why a packet without a slice is refused.
const NO_SLICE: &str = "packet holds no NAL unit besides parameter sets and delimiters";

/// Position of the first byte of the next `00 00 01` at or after `from`.
///
/// Looks at every third byte while it is above 1: a start code is
/// `00 00 01`, so a byte above 1 is none of its bytes, and no start code
/// can end on it or on either of the two bytes after it (the scan of
/// FFmpeg's `ff_avc_find_startcode`).
fn find_start_code(data: &[u8], from: usize) -> Option<usize> {
    let mut at = from.checked_add(2)?;
    while let Some(&byte) = data.get(at) {
        if byte > 1 {
            at += 3;
        } else if byte == 0 {
            at += 1;
        } else if data[at - 1] == 0 && data[at - 2] == 0 {
            return Some(at - 2);
        } else {
            at += 3;
        }
    }
    None
}

/// The NAL units of an Annex B byte stream, without start codes. Zero
/// bytes before a start code belong to no NAL unit (a NAL unit never ends
/// with a zero byte).
fn annex_b_units(data: &[u8]) -> impl Iterator<Item = Result<&[u8], &'static str>> + '_ {
    let first = find_start_code(data, 0)
        .filter(|&first| data[..first].iter().all(|&byte| byte == 0))
        .map(|first| first + 3);
    let mut next_start = Some(first.ok_or("packet is not an Annex B byte stream"));
    std::iter::from_fn(move || {
        let start = match next_start.take()? {
            Ok(start) => start,
            Err(error) => return Some(Err(error)),
        };
        let next = find_start_code(data, start);
        let mut unit = &data[start..next.unwrap_or(data.len())];
        while let [rest @ .., 0] = unit {
            unit = rest;
        }
        if unit.is_empty() {
            return Some(Err("packet holds an empty NAL unit"));
        }
        next_start = next.map(|position| Ok(position + 3));
        Some(Ok(unit))
    })
}

/// Split an Annex B byte stream into NAL units without start codes.
#[cfg(test)]
pub(crate) fn split(data: &[u8]) -> Result<Vec<&[u8]>, &'static str> {
    annex_b_units(data).collect()
}

/// The NAL units of a packet whose units each follow their length as a
/// 4-byte big-endian number: where each unit's length starts and where
/// the unit ends.
fn length_prefixed_units(
    packet: &[u8],
) -> impl Iterator<Item = Result<Range<usize>, &'static str>> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= packet.len() {
            return None;
        }
        let start = at;
        // An error ends the walk.
        at = packet.len();
        let Some(length) = packet.get(start..start + 4) else {
            return Some(Err("packet ends inside a NAL unit length"));
        };
        let len = u32::from_be_bytes([length[0], length[1], length[2], length[3]]);
        if len == 0 {
            return Some(Err("packet holds an empty NAL unit"));
        }
        let end = usize::try_from(len)
            .ok()
            .and_then(|len| (start + 4).checked_add(len))
            .filter(|&end| end <= packet.len());
        let Some(end) = end else {
            return Some(Err("a NAL unit runs past the end of its packet"));
        };
        at = end;
        Some(Ok(start..end))
    })
}

/// What a sample does with a NAL unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NalRole {
    /// Stored in the sample.
    Keep,
    /// Left out: access unit delimiters and filler data, which MP4 samples
    /// do not carry.
    Drop,
    /// A parameter set: must equal one of the configuration record, then
    /// left out.
    ParameterSet,
}

fn check_parameter_set(unit: &[u8], parameter_sets: &[Vec<u8>]) -> Result<(), String> {
    if parameter_sets.iter().any(|known| known.as_slice() == unit) {
        return Ok(());
    }
    Err(format!(
        "an in-band parameter set (NAL header {:#04x}) differs from the configuration record",
        unit[0]
    ))
}

/// The sample for `packet`: its kept NAL units with 4-byte lengths.
///
/// - `framing` says how the packet's NAL units are delimited: Annex B
///   start codes or 4-byte lengths.
/// - `role` classifies each NAL unit.
/// - `parameter_sets` are the NAL units of the configuration record.
pub(crate) fn sample(
    packet: &Bytes,
    framing: PacketFraming,
    role: impl Fn(&[u8]) -> NalRole,
    parameter_sets: &[Vec<u8>],
) -> Result<Bytes, String> {
    match framing {
        PacketFraming::AnnexB => from_annex_b(packet, role, parameter_sets),
        PacketFraming::LengthPrefixed4 => from_length_prefixed(packet, role, parameter_sets),
        other => Err(format!(
            "an H.264 or HEVC packet has start codes or 4-byte lengths, not {other:?} framing"
        )),
    }
}

/// The sample of an Annex B packet: the kept units, copied behind their
/// lengths.
fn from_annex_b(
    packet: &[u8],
    role: impl Fn(&[u8]) -> NalRole,
    parameter_sets: &[Vec<u8>],
) -> Result<Bytes, String> {
    // Each unit has at least one byte and a start code of at least three,
    // which becomes a 4-byte length.
    let mut out = Vec::with_capacity(packet.len() + packet.len() / 4 + 4);
    for unit in annex_b_units(packet) {
        let unit = unit?;
        match role(unit) {
            NalRole::Drop => {}
            NalRole::ParameterSet => check_parameter_set(unit, parameter_sets)?,
            NalRole::Keep => {
                let len = u32::try_from(unit.len())
                    .map_err(|_| "NAL unit larger than 4 GiB".to_owned())?;
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(unit);
            }
        }
    }
    if out.is_empty() {
        return Err(NO_SLICE.into());
    }
    Ok(Bytes::from(out))
}

/// The sample of a packet that already has 4-byte lengths: the kept units
/// as they are. When the units left out (delimiters, filler, parameter
/// sets) all come before or after the kept ones, as encoders write them,
/// the sample is a slice of the packet and nothing is copied; otherwise
/// the kept units are copied.
fn from_length_prefixed(
    packet: &Bytes,
    role: impl Fn(&[u8]) -> NalRole,
    parameter_sets: &[Vec<u8>],
) -> Result<Bytes, String> {
    let mut kept: Option<Range<usize>> = None;
    let mut gap = false;
    for unit in length_prefixed_units(packet) {
        let unit = unit?;
        let nal = &packet[unit.start + 4..unit.end];
        match role(nal) {
            NalRole::Drop => {}
            NalRole::ParameterSet => check_parameter_set(nal, parameter_sets)?,
            NalRole::Keep => match &mut kept {
                None => kept = Some(unit),
                Some(run) => {
                    gap |= run.end != unit.start;
                    run.end = unit.end;
                }
            },
        }
    }
    let run = kept.ok_or(NO_SLICE)?;
    if !gap {
        return Ok(packet.slice(run));
    }
    let mut out = Vec::with_capacity(run.len());
    for unit in length_prefixed_units(packet) {
        let unit = unit?;
        if role(&packet[unit.start + 4..unit.end]) == NalRole::Keep {
            out.extend_from_slice(&packet[unit]);
        }
    }
    Ok(Bytes::from(out))
}

/// Read a `u16`-length-prefixed NAL unit at `*at` of a configuration
/// record, advancing `*at`.
pub(crate) fn read_parameter_set<'a>(
    record: &'a [u8],
    at: &mut usize,
) -> Result<&'a [u8], &'static str> {
    let len = record
        .get(*at..*at + 2)
        .map(|bytes| usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
        .ok_or("configuration record is truncated")?;
    let unit = record
        .get(*at + 2..*at + 2 + len)
        .ok_or("configuration record is truncated")?;
    if unit.is_empty() {
        return Err("configuration record holds an empty parameter set");
    }
    *at += 2 + len;
    Ok(unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annex_b_splits_on_three_and_four_byte_start_codes() {
        let data = [0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x65, 3];
        assert_eq!(
            split(&data).unwrap(),
            vec![&[0x67, 1][..], &[0x68, 2][..], &[0x65, 3][..]]
        );
        assert!(split(&[0x65, 3]).is_err());
        assert!(split(&[1, 0, 0, 1, 0x65]).is_err());
        assert!(split(&[0, 0, 1, 0, 0, 0, 1, 0x65]).is_err());
    }

    /// The skipping scan finds the same start codes as a byte-by-byte one,
    /// wherever they sit and whatever surrounds them.
    #[test]
    fn the_start_code_scan_matches_a_plain_search() {
        let plain = |data: &[u8], from: usize| {
            data.get(from..)?
                .windows(3)
                .position(|window| window == [0, 0, 1])
                .map(|position| position + from)
        };
        let mut state = 0x2545_F491_u32;
        for case in 0..2_000 {
            let len = case % 40;
            let data: Vec<u8> = (0..len)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    // Mostly 0 and 1, so start codes and near misses are
                    // common.
                    [0, 0, 0, 1, 2, 0xFF][usize::try_from(state % 6).unwrap()]
                })
                .collect();
            for from in 0..=len + 1 {
                assert_eq!(
                    find_start_code(&data, from),
                    plain(&data, from),
                    "{data:?} from {from}"
                );
            }
        }
    }

    fn role(unit: &[u8]) -> NalRole {
        match unit[0] {
            0x09 | 0x0C => NalRole::Drop,
            0x67 | 0x68 => NalRole::ParameterSet,
            _ => NalRole::Keep,
        }
    }

    /// `units` behind 4-byte lengths.
    fn length_prefixed(units: &[&[u8]]) -> Bytes {
        let mut out = Vec::new();
        for unit in units {
            out.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
            out.extend_from_slice(unit);
        }
        Bytes::from(out)
    }

    const KNOWN: [&[u8]; 2] = [&[0x67, 1, 2], &[0x68, 3]];

    fn known() -> Vec<Vec<u8>> {
        KNOWN.iter().map(|unit| unit.to_vec()).collect()
    }

    #[test]
    fn samples_carry_length_prefixed_units_without_delimiters_or_parameter_sets() {
        let packet = Bytes::from_static(&[
            0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x06, 5,
            0x80, 0, 0, 1, 0x65, 0xAA, 0xBB,
        ]);
        let stored = sample(&packet, PacketFraming::AnnexB, role, &known()).unwrap();
        assert_eq!(
            stored.as_ref(),
            &[0, 0, 0, 3, 0x06, 5, 0x80, 0, 0, 0, 3, 0x65, 0xAA, 0xBB]
        );
    }

    #[test]
    fn length_prefixed_packets_give_the_annex_b_sample_without_a_copy() {
        let units: [&[u8]; 5] = [
            &[0x09, 0xF0],
            KNOWN[0],
            KNOWN[1],
            &[0x06, 5, 0x80],
            &[0x65, 0xAA],
        ];
        let mut annex_b = Vec::new();
        for unit in units {
            annex_b.extend_from_slice(&[0, 0, 0, 1]);
            annex_b.extend_from_slice(unit);
        }
        let expected =
            sample(&Bytes::from(annex_b), PacketFraming::AnnexB, role, &known()).unwrap();
        let packet = length_prefixed(&units);
        let stored = sample(&packet, PacketFraming::LengthPrefixed4, role, &known()).unwrap();
        assert_eq!(stored, expected);
        // The sample points into the packet: nothing was copied.
        let inside = packet.as_ptr_range();
        assert!(inside.contains(&stored.as_ptr()), "the sample was copied");
        assert_eq!(stored.as_ptr_range().end, inside.end);
    }

    #[test]
    fn a_unit_left_out_between_kept_ones_is_skipped_by_a_copy() {
        // Filler data between two slices, then a trailing delimiter.
        let units: [&[u8]; 4] = [&[0x65, 1], &[0x0C, 0xFF], &[0x65, 2], &[0x09, 0xF0]];
        let stored = sample(
            &length_prefixed(&units),
            PacketFraming::LengthPrefixed4,
            role,
            &known(),
        )
        .unwrap();
        assert_eq!(stored, length_prefixed(&[&[0x65, 1], &[0x65, 2]]));
    }

    #[test]
    fn a_parameter_set_that_differs_from_the_record_is_an_error() {
        let packet = Bytes::from_static(&[0, 0, 1, 0x67, 1, 9, 0, 0, 1, 0x65, 0xAA]);
        let error = sample(&packet, PacketFraming::AnnexB, role, &[vec![0x67, 1, 2]]).unwrap_err();
        assert!(error.contains("0x67"), "{error}");
        let only_headers = Bytes::from_static(&[0, 0, 1, 0x09, 0xF0, 0, 0, 1, 0x67, 1, 2]);
        assert!(sample(
            &only_headers,
            PacketFraming::AnnexB,
            role,
            &[vec![0x67, 1, 2]]
        )
        .is_err());
    }

    #[test]
    fn malformed_length_prefixed_packets_are_errors() {
        let lp = PacketFraming::LengthPrefixed4;
        let different = length_prefixed(&[&[0x67, 1, 9], &[0x65, 0xAA]]);
        let error = sample(&different, lp, role, &known()).unwrap_err();
        assert!(error.contains("differs"), "{error}");
        let only_headers = length_prefixed(&[&[0x09, 0xF0], KNOWN[0], KNOWN[1]]);
        assert_eq!(
            sample(&only_headers, lp, role, &known()).unwrap_err(),
            NO_SLICE
        );
        let cases: [(&[u8], &str); 5] = [
            (&[0, 0, 0, 0, 0, 0, 0, 1, 0x65], "empty"),
            (&[0, 0, 0, 3, 0x65, 0xAA], "past the end"),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0x65], "past the end"),
            (&[0, 0, 0, 1, 0x65, 0, 0], "inside a NAL unit length"),
            (&[0, 0, 1, 0x65, 0xAA], "past the end"),
        ];
        for (data, expected) in cases {
            let error = sample(&Bytes::from_static(data), lp, role, &known()).unwrap_err();
            assert!(error.contains(expected), "{data:?}: {error}");
        }
        let empty = sample(&Bytes::new(), lp, role, &known()).unwrap_err();
        assert_eq!(empty, NO_SLICE);
    }

    #[test]
    fn other_framings_are_refused() {
        for framing in [PacketFraming::Raw, PacketFraming::Obu] {
            let packet = length_prefixed(&[&[0x65, 0xAA]]);
            let error = sample(&packet, framing, role, &known()).unwrap_err();
            assert!(error.contains(&format!("{framing:?}")), "{error}");
        }
    }

    #[test]
    fn record_parameter_sets_are_read_with_their_lengths() {
        let record = [0, 2, 0x67, 1, 0, 1, 0x68, 0, 5];
        let mut at = 0;
        assert_eq!(read_parameter_set(&record, &mut at), Ok(&[0x67, 1][..]));
        assert_eq!(read_parameter_set(&record, &mut at), Ok(&[0x68][..]));
        assert!(read_parameter_set(&record, &mut at).is_err());
        assert!(read_parameter_set(&[0, 0], &mut 0).is_err());
    }
}
