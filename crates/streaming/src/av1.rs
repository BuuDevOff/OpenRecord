//! AV1 low-overhead bitstream handling for Enhanced RTMP.
//!
//! Enhanced RTMP v2 carries the `av1C` record (AV1 Codec ISO Media File
//! Format Binding) in SequenceStart and the OBUs of one temporal unit in
//! CodedFrames. Temporal delimiter OBUs are stripped, as the ISOBMFF
//! binding requires for stored samples. When an encoder (rav1e among
//! them) produces an `av1C` without `configOBUs`, the sequence header OBU
//! of the first keyframe is appended, as FFmpeg's FLV muxer does through
//! `ff_isom_write_av1c(..., 1)` in `libavformat/flvenc.c`.
//!
//! The OBU parser duplicates the one in `openrecord-muxing`: adapters may
//! not depend on each other (ADR-0002).

const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_TEMPORAL_DELIMITER: u8 = 2;

/// Size of an `av1C` record without `configOBUs`.
const AV1C_FIXED_LEN: usize = 4;

/// Why AV1 data was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Av1Error {
    /// An OBU is malformed or runs past its packet.
    MalformedObu,
    /// The `av1C` record is too short or has a wrong marker or version.
    InvalidConfig,
    /// The `av1C` has no `configOBUs` and the keyframe no sequence header.
    MissingSequenceHeader,
}

/// One OBU: its type and its byte range, header included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Obu {
    kind: u8,
    start: usize,
    end: usize,
}

fn parse_obus(data: &[u8]) -> Result<Vec<Obu>, Av1Error> {
    let mut obus = Vec::new();
    let mut pos = 0;
    while pos < data.len() {
        let header = data[pos];
        if header & 0x80 != 0 {
            return Err(Av1Error::MalformedObu);
        }
        let kind = (header >> 3) & 0x0F;
        let has_extension = header & 0x04 != 0;
        let has_size = header & 0x02 != 0;
        let mut cursor = pos + 1 + usize::from(has_extension);
        if cursor > data.len() {
            return Err(Av1Error::MalformedObu);
        }
        let payload_len = if has_size {
            let (value, len) = read_leb128(&data[cursor..])?;
            cursor += len;
            usize::try_from(value).map_err(|_| Av1Error::MalformedObu)?
        } else {
            data.len() - cursor
        };
        let end = cursor
            .checked_add(payload_len)
            .filter(|&end| end <= data.len())
            .ok_or(Av1Error::MalformedObu)?;
        obus.push(Obu {
            kind,
            start: pos,
            end,
        });
        pos = end;
    }
    Ok(obus)
}

/// An unsigned LEB128 value of at most 8 bytes and its length.
fn read_leb128(data: &[u8]) -> Result<(u64, usize), Av1Error> {
    let mut value = 0_u64;
    for (index, byte) in data.iter().take(8).enumerate() {
        value |= u64::from(byte & 0x7F) << (index * 7);
        if byte & 0x80 == 0 {
            return Ok((value, index + 1));
        }
    }
    Err(Av1Error::MalformedObu)
}

/// Append the OBUs of `data` to `out`, without temporal delimiters.
pub(crate) fn strip_temporal_delimiters(data: &[u8], out: &mut Vec<u8>) -> Result<(), Av1Error> {
    for obu in parse_obus(data)? {
        if obu.kind != OBU_TEMPORAL_DELIMITER {
            out.extend_from_slice(&data[obu.start..obu.end]);
        }
    }
    Ok(())
}

/// Check the marker, version and length of an `av1C` record.
pub(crate) fn check_config(av1c: &[u8]) -> Result<(), Av1Error> {
    // marker (1 bit) = 1, version (7 bits) = 1.
    if av1c.len() < AV1C_FIXED_LEN || av1c[0] != 0x81 {
        return Err(Av1Error::InvalidConfig);
    }
    Ok(())
}

/// The `av1C` to send: `av1c` itself when it carries `configOBUs`,
/// otherwise `av1c` followed by the sequence header OBU of `keyframe`.
pub(crate) fn config_with_sequence_header(
    av1c: &[u8],
    keyframe: &[u8],
) -> Result<Vec<u8>, Av1Error> {
    check_config(av1c)?;
    if av1c.len() > AV1C_FIXED_LEN {
        return Ok(av1c.to_vec());
    }
    let header = parse_obus(keyframe)?
        .into_iter()
        .find(|obu| obu.kind == OBU_SEQUENCE_HEADER)
        .ok_or(Av1Error::MissingSequenceHeader)?;
    let mut out = av1c.to_vec();
    out.extend_from_slice(&keyframe[header.start..header.end]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An OBU with a size field: header byte, LEB128 size, payload.
    fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![(kind << 3) | 0x02];
        let mut size = payload.len();
        loop {
            let byte = u8::try_from(size & 0x7F).unwrap();
            size >>= 7;
            if size == 0 {
                out.push(byte);
                break;
            }
            out.push(byte | 0x80);
        }
        out.extend_from_slice(payload);
        out
    }

    const TD: [u8; 2] = [0x12, 0x00];

    #[test]
    fn leb128_sizes_are_decoded() {
        assert_eq!(read_leb128(&[0x05]), Ok((5, 1)));
        assert_eq!(read_leb128(&[0x80, 0x01]), Ok((128, 2)));
        assert_eq!(read_leb128(&[0x80; 9]), Err(Av1Error::MalformedObu));
    }

    #[test]
    fn temporal_delimiters_are_stripped() {
        let mut data = TD.to_vec();
        data.extend(obu(OBU_SEQUENCE_HEADER, &[1, 2, 3]));
        data.extend(TD);
        data.extend(obu(6, &[9; 200]));
        let mut out = Vec::new();
        strip_temporal_delimiters(&data, &mut out).unwrap();
        let mut expected = obu(OBU_SEQUENCE_HEADER, &[1, 2, 3]);
        expected.extend(obu(6, &[9; 200]));
        assert_eq!(out, expected);
    }

    #[test]
    fn the_sequence_header_is_appended_to_an_empty_av1c() {
        let av1c = [0x81, 0x00, 0x0C, 0x00];
        let header = obu(OBU_SEQUENCE_HEADER, &[0xAA, 0xBB]);
        let mut keyframe = TD.to_vec();
        keyframe.extend(&header);
        keyframe.extend(obu(6, &[0]));
        let config = config_with_sequence_header(&av1c, &keyframe).unwrap();
        let mut expected = av1c.to_vec();
        expected.extend(&header);
        assert_eq!(config, expected);

        // A record that already carries configOBUs is kept as it is.
        let full = [0x81, 0x00, 0x0C, 0x00, 0x0A, 0x01, 0x00];
        assert_eq!(config_with_sequence_header(&full, &keyframe).unwrap(), full);

        assert_eq!(
            config_with_sequence_header(&av1c, &obu(6, &[0])),
            Err(Av1Error::MissingSequenceHeader)
        );
        assert_eq!(
            config_with_sequence_header(&[0x01, 0, 0, 0], &keyframe),
            Err(Av1Error::InvalidConfig)
        );
        assert_eq!(check_config(&[0x81, 0]), Err(Av1Error::InvalidConfig));
    }

    #[test]
    fn malformed_obus_are_rejected() {
        let mut out = Vec::new();
        assert_eq!(
            strip_temporal_delimiters(&[0x80], &mut out),
            Err(Av1Error::MalformedObu)
        );
        assert_eq!(
            strip_temporal_delimiters(&[0x32, 0x05, 1, 2], &mut out),
            Err(Av1Error::MalformedObu)
        );
    }
}
