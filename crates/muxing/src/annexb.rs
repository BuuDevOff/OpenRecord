//! H.264 and HEVC samples for ISO BMFF (ISO/IEC 14496-15): encoders write
//! Annex B byte streams, MP4 samples store each NAL unit behind a 4-byte
//! big-endian length.
//!
//! `avc1` and `hvc1` sample entries keep the parameter sets in the
//! configuration record only. Parameter sets found in a packet are checked
//! byte for byte against the record and left out of the sample: a
//! different one would change how the stream decodes, so it is an error,
//! never dropped silently.

use bytes::Bytes;

/// Position of the first byte of the next `00 00 01` at or after `from`.
fn find_start_code(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?
        .windows(3)
        .position(|window| window == [0, 0, 1])
        .map(|position| position + from)
}

/// Split an Annex B byte stream into NAL units without start codes. Zero
/// bytes before a start code belong to no NAL unit (a NAL unit never ends
/// with a zero byte).
pub(crate) fn split(data: &[u8]) -> Result<Vec<&[u8]>, &'static str> {
    let first = find_start_code(data, 0).ok_or("packet is not an Annex B byte stream")?;
    if data[..first].iter().any(|&byte| byte != 0) {
        return Err("packet is not an Annex B byte stream");
    }
    let mut units = Vec::new();
    let mut start = first + 3;
    loop {
        let next = find_start_code(data, start);
        let mut unit = &data[start..next.unwrap_or(data.len())];
        while let [rest @ .., 0] = unit {
            unit = rest;
        }
        if unit.is_empty() {
            return Err("packet holds an empty NAL unit");
        }
        units.push(unit);
        match next {
            Some(position) => start = position + 3,
            None => return Ok(units),
        }
    }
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

/// The sample for an Annex B `packet`: kept NAL units with 4-byte lengths.
///
/// - `role` classifies each NAL unit.
/// - `parameter_sets` are the NAL units of the configuration record.
pub(crate) fn sample(
    packet: &[u8],
    role: impl Fn(&[u8]) -> NalRole,
    parameter_sets: &[Vec<u8>],
) -> Result<Bytes, String> {
    let units = split(packet)?;
    let mut out = Vec::with_capacity(packet.len() + 4 * units.len());
    for unit in units {
        match role(unit) {
            NalRole::Drop => {}
            NalRole::ParameterSet => {
                if !parameter_sets.iter().any(|known| known.as_slice() == unit) {
                    return Err(format!(
                        "an in-band parameter set (NAL header {:#04x}) differs from the \
                         configuration record",
                        unit[0]
                    ));
                }
            }
            NalRole::Keep => {
                let len = u32::try_from(unit.len())
                    .map_err(|_| "NAL unit larger than 4 GiB".to_owned())?;
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(unit);
            }
        }
    }
    if out.is_empty() {
        return Err("packet holds no NAL unit besides parameter sets and delimiters".into());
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

    fn role(unit: &[u8]) -> NalRole {
        match unit[0] {
            0x09 => NalRole::Drop,
            0x67 | 0x68 => NalRole::ParameterSet,
            _ => NalRole::Keep,
        }
    }

    #[test]
    fn samples_carry_length_prefixed_units_without_delimiters_or_parameter_sets() {
        let packet = [
            0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x06, 5,
            0x80, 0, 0, 1, 0x65, 0xAA, 0xBB,
        ];
        let known = [vec![0x67, 1, 2], vec![0x68, 3]];
        let stored = sample(&packet, role, &known).unwrap();
        assert_eq!(
            stored.as_ref(),
            &[0, 0, 0, 3, 0x06, 5, 0x80, 0, 0, 0, 3, 0x65, 0xAA, 0xBB]
        );
    }

    #[test]
    fn a_parameter_set_that_differs_from_the_record_is_an_error() {
        let packet = [0, 0, 1, 0x67, 1, 9, 0, 0, 1, 0x65, 0xAA];
        let error = sample(&packet, role, &[vec![0x67, 1, 2]]).unwrap_err();
        assert!(error.contains("0x67"), "{error}");
        let only_headers = [0, 0, 1, 0x09, 0xF0, 0, 0, 1, 0x67, 1, 2];
        assert!(sample(&only_headers, role, &[vec![0x67, 1, 2]]).is_err());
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
