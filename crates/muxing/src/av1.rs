//! AV1 low-overhead bitstream parsing for the ISOBMFF binding
//! (AV1 Codec ISO Media File Format Binding, AOMedia).

use bytes::Bytes;

const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_TEMPORAL_DELIMITER: u8 = 2;

/// One OBU inside a packet: its type and its byte range, header included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Obu {
    pub kind: u8,
    pub start: usize,
    pub end: usize,
}

/// Split a packet into OBUs. Rejects malformed input instead of guessing.
pub(crate) fn parse_obus(data: &[u8]) -> Result<Vec<Obu>, &'static str> {
    obus(data).collect()
}

/// The OBUs of a packet, in order, without collecting them. A malformed
/// OBU ends the iteration with its error.
fn obus(data: &[u8]) -> impl Iterator<Item = Result<Obu, &'static str>> + '_ {
    let mut pos = 0;
    let mut failed = false;
    std::iter::from_fn(move || {
        if failed || pos >= data.len() {
            return None;
        }
        let obu = obu_at(data, pos);
        match &obu {
            Ok(obu) => pos = obu.end,
            Err(_) => failed = true,
        }
        Some(obu)
    })
}

/// The OBU that starts at `pos`.
fn obu_at(data: &[u8], pos: usize) -> Result<Obu, &'static str> {
    let header = data[pos];
    if header & 0x80 != 0 {
        return Err("OBU forbidden bit is set");
    }
    let kind = (header >> 3) & 0x0F;
    let has_extension = header & 0x04 != 0;
    let has_size = header & 0x02 != 0;
    let mut cursor = pos + 1 + usize::from(has_extension);
    if cursor > data.len() {
        return Err("truncated OBU header");
    }
    let payload_len = if has_size {
        let (value, len) = read_leb128(&data[cursor..])?;
        cursor += len;
        usize::try_from(value).map_err(|_| "OBU size does not fit in memory")?
    } else {
        data.len() - cursor
    };
    let end = cursor
        .checked_add(payload_len)
        .filter(|&end| end <= data.len())
        .ok_or("OBU larger than its packet")?;
    Ok(Obu {
        kind,
        start: pos,
        end,
    })
}

/// Decode an unsigned LEB128 value of at most 8 bytes, as AV1 uses for
/// OBU sizes. Returns the value and the number of bytes read.
fn read_leb128(data: &[u8]) -> Result<(u64, usize), &'static str> {
    let mut value = 0_u64;
    for (index, byte) in data.iter().take(8).enumerate() {
        value |= u64::from(byte & 0x7F) << (index * 7);
        if byte & 0x80 == 0 {
            return Ok((value, index + 1));
        }
    }
    Err("invalid LEB128 OBU size")
}

/// The sample to store for a packet: the packet without its temporal
/// delimiter OBUs, which the binding says should not be stored. Zero-copy
/// and allocation-free when the remaining OBUs are contiguous, which is
/// the usual case (a leading temporal delimiter).
pub(crate) fn sample_payload(data: &Bytes) -> Result<Bytes, &'static str> {
    // The span from the first kept OBU to the last, and whether a dropped
    // one sits inside it.
    let mut span: Option<(usize, usize)> = None;
    let mut contiguous = true;
    for obu in obus(data) {
        let obu = obu?;
        if obu.kind == OBU_TEMPORAL_DELIMITER {
            continue;
        }
        span = Some(match span {
            None => (obu.start, obu.end),
            Some((start, end)) => {
                contiguous &= end == obu.start;
                (start, obu.end)
            }
        });
    }
    let Some((start, end)) = span else {
        return Err("packet holds no OBU besides temporal delimiters");
    };
    if contiguous {
        return Ok(data.slice(start..end));
    }
    let mut out = Vec::with_capacity(data.len());
    for obu in obus(data) {
        let obu = obu?;
        if obu.kind != OBU_TEMPORAL_DELIMITER {
            out.extend_from_slice(&data[obu.start..obu.end]);
        }
    }
    Ok(Bytes::from(out))
}

/// The first sequence header OBU of a packet, header included, as
/// `av1C.configOBUs` expects it.
pub(crate) fn sequence_header(data: &[u8]) -> Result<Option<&[u8]>, &'static str> {
    Ok(parse_obus(data)?
        .into_iter()
        .find(|obu| obu.kind == OBU_SEQUENCE_HEADER)
        .map(|obu| &data[obu.start..obu.end]))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An OBU with a size field: header byte, LEB128 size, payload.
    pub(crate) fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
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

    pub(crate) const TD: [u8; 2] = [0x12, 0x00];

    #[test]
    fn leb128_sizes_are_decoded() {
        assert_eq!(read_leb128(&[0x05]), Ok((5, 1)));
        assert_eq!(read_leb128(&[0x80, 0x01]), Ok((128, 2)));
        assert!(read_leb128(&[0x80; 9]).is_err());
    }

    #[test]
    fn packets_split_into_obus() {
        let mut data = TD.to_vec();
        data.extend(obu(OBU_SEQUENCE_HEADER, &[1, 2, 3]));
        data.extend(obu(6, &[9; 200]));
        let obus = parse_obus(&data).unwrap();
        let kinds: Vec<u8> = obus.iter().map(|obu| obu.kind).collect();
        assert_eq!(kinds, vec![2, 1, 6]);
        assert_eq!(obus[2].end, data.len());
    }

    #[test]
    fn temporal_delimiters_are_stripped_without_copying() {
        let mut data = TD.to_vec();
        data.extend(obu(6, &[7; 10]));
        let data = Bytes::from(data);
        let sample = sample_payload(&data).unwrap();
        assert_eq!(sample.as_ref(), &data[2..]);
        // Zero-copy: the sample points into the original buffer.
        assert_eq!(sample.as_ptr(), data[2..].as_ptr());
    }

    #[test]
    fn interleaved_delimiters_are_removed_by_copying() {
        let mut data = obu(6, &[1]);
        data.extend(TD);
        data.extend(obu(6, &[2]));
        let sample = sample_payload(&Bytes::from(data)).unwrap();
        let mut expected = obu(6, &[1]);
        expected.extend(obu(6, &[2]));
        assert_eq!(sample.as_ref(), expected.as_slice());
    }

    #[test]
    fn the_sequence_header_is_found_with_its_header() {
        let header = obu(OBU_SEQUENCE_HEADER, &[0xAA, 0xBB]);
        let mut data = TD.to_vec();
        data.extend(&header);
        data.extend(obu(6, &[0]));
        assert_eq!(sequence_header(&data), Ok(Some(header.as_slice())));
        assert_eq!(sequence_header(&obu(6, &[0])), Ok(None));
    }

    #[test]
    fn malformed_packets_are_rejected() {
        assert!(parse_obus(&[0x80]).is_err());
        assert!(parse_obus(&[0x32, 0x05, 1, 2]).is_err());
        assert!(sample_payload(&Bytes::from_static(&TD)).is_err());
    }
}
