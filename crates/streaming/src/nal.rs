//! H.264 and HEVC NAL unit framing for FLV.
//!
//! FLV carries NAL units with big-endian length prefixes, as MP4 does.
//! Annex B input (start codes `00 00 01` or `00 00 00 01`) is converted to
//! 4-byte prefixes, as FFmpeg's FLV muxer does with `ff_nal_parse_units_buf`
//! and `ff_hevc_annexb2mp4_buf` (`libavformat/flvenc.c`). Access unit
//! delimiters are dropped: they carry nothing a demuxer needs. The
//! decoder configuration record then has to declare 4-byte lengths:
//! `lengthSizeMinusOne` (the low two bits of byte 4 of `avcC`, ISO/IEC
//! 14496-15 5.3.3.1, and of byte 21 of `hvcC`, 8.3.3.1) is set to 3.
//! Packets that already have 4-byte lengths are sent as they are, from
//! their own buffer, without their delimiters (ADR-0051).

use std::ops::Range;

/// The codec whose NAL header to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NalCodec {
    H264,
    Hevc,
}

/// Why a packet or a configuration record was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NalError {
    /// The packet does not start with a start code.
    NotAnnexB,
    /// A NAL unit length is zero or runs past the end of the packet.
    NotLengthPrefixed,
    /// The configuration record is too short or has another version.
    InvalidConfig,
}

const H264_AUD: u8 = 9;
const HEVC_AUD: u8 = 35;

/// Smallest `avcC`: version, profile, compatibility, level, length size,
/// SPS count.
const AVCC_MIN_LEN: usize = 6;
const AVCC_LENGTH_SIZE_BYTE: usize = 4;

/// Smallest `hvcC`: the 23-byte fixed part.
const HVCC_MIN_LEN: usize = 23;
const HVCC_LENGTH_SIZE_BYTE: usize = 21;

fn is_access_unit_delimiter(codec: NalCodec, nal: &[u8]) -> bool {
    match (codec, nal.first()) {
        (NalCodec::H264, Some(&header)) => header & 0x1F == H264_AUD,
        (NalCodec::Hevc, Some(&header)) => (header >> 1) & 0x3F == HEVC_AUD,
        (_, None) => false,
    }
}

/// Position of the next `00 00 01` at or after `from`.
fn find_start_code(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?
        .windows(3)
        .position(|window| window == [0, 0, 1])
        .map(|offset| from + offset)
}

/// Append the NAL units of Annex B `data` to `out` with 4-byte length
/// prefixes, without access unit delimiters.
pub(crate) fn annex_b_to_length_prefixed(
    codec: NalCodec,
    data: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), NalError> {
    let first = find_start_code(data, 0).ok_or(NalError::NotAnnexB)?;
    if data[..first].iter().any(|&b| b != 0) {
        return Err(NalError::NotAnnexB);
    }
    let mut start = first + 3;
    loop {
        let next = find_start_code(data, start);
        let mut end = next.unwrap_or(data.len());
        // Zero bytes before a start code (the first byte of a 4-byte
        // start code, trailing_zero_8bits) belong to no NAL unit.
        while end > start && data[end - 1] == 0 {
            end -= 1;
        }
        let nal = &data[start..end];
        if !nal.is_empty() && !is_access_unit_delimiter(codec, nal) {
            let len = u32::try_from(nal.len()).map_err(|_| NalError::NotAnnexB)?;
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(nal);
        }
        match next {
            Some(position) => start = position + 3,
            None => return Ok(()),
        }
    }
}

/// Set `runs` to the byte ranges of `data`, NAL units each already behind
/// its 4-byte big-endian length, that are left once its access unit
/// delimiters are dropped: the units between delimiters, as they are, in
/// order and never empty. One range when the delimiters are all at the
/// ends, as encoders write them. Every length is checked before a range is
/// set; on an error `runs` is left empty.
pub(crate) fn length_prefixed_runs(
    codec: NalCodec,
    data: &[u8],
    runs: &mut Vec<Range<usize>>,
) -> Result<(), NalError> {
    runs.clear();
    let mut run = 0;
    let mut at = 0;
    while at < data.len() {
        let end = data
            .get(at..at + 4)
            .map(|length| u32::from_be_bytes([length[0], length[1], length[2], length[3]]))
            .filter(|&len| len > 0)
            .and_then(|len| usize::try_from(len).ok())
            .and_then(|len| (at + 4).checked_add(len))
            .filter(|&end| end <= data.len());
        let Some(end) = end else {
            runs.clear();
            return Err(NalError::NotLengthPrefixed);
        };
        if is_access_unit_delimiter(codec, &data[at + 4..end]) {
            if run < at {
                runs.push(run..at);
            }
            run = end;
        }
        at = end;
    }
    if run < data.len() {
        runs.push(run..data.len());
    }
    Ok(())
}

/// The NAL unit length size a configuration record declares:
/// `lengthSizeMinusOne + 1` bytes.
pub(crate) fn length_size(codec: NalCodec, config: &[u8]) -> Result<u8, NalError> {
    check_config(codec, config)?;
    let byte = match codec {
        NalCodec::H264 => AVCC_LENGTH_SIZE_BYTE,
        NalCodec::Hevc => HVCC_LENGTH_SIZE_BYTE,
    };
    Ok((config[byte] & 3) + 1)
}

/// A copy of `config` that declares 4-byte NAL unit lengths.
pub(crate) fn with_four_byte_lengths(codec: NalCodec, config: &[u8]) -> Result<Vec<u8>, NalError> {
    let (min_len, byte) = match codec {
        NalCodec::H264 => (AVCC_MIN_LEN, AVCC_LENGTH_SIZE_BYTE),
        NalCodec::Hevc => (HVCC_MIN_LEN, HVCC_LENGTH_SIZE_BYTE),
    };
    check_config(codec, config)?;
    debug_assert!(config.len() >= min_len);
    let mut out = config.to_vec();
    out[byte] = match codec {
        // Six reserved bits set to 1, then lengthSizeMinusOne.
        NalCodec::H264 => 0xFC | 3,
        // constantFrameRate, numTemporalLayers and temporalIdNested are
        // kept.
        NalCodec::Hevc => (out[byte] & 0xFC) | 3,
    };
    Ok(out)
}

/// Check the version and the fixed part of a configuration record.
pub(crate) fn check_config(codec: NalCodec, config: &[u8]) -> Result<(), NalError> {
    let min_len = match codec {
        NalCodec::H264 => AVCC_MIN_LEN,
        NalCodec::Hevc => HVCC_MIN_LEN,
    };
    if config.len() < min_len || config[0] != 1 {
        return Err(NalError::InvalidConfig);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(codec: NalCodec, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        annex_b_to_length_prefixed(codec, data, &mut out).unwrap();
        out
    }

    #[test]
    fn three_and_four_byte_start_codes_become_length_prefixes() {
        let data = [
            0, 0, 0, 1, 0x67, 0x42, 0xC0, // SPS, 4-byte start code
            0, 0, 1, 0x68, 0xCE, // PPS, 3-byte start code
            0, 0, 0, 1, 0x65, 0x88, 0x00, 0x00, 0x03, 0x01, // IDR, emulation bytes kept
        ];
        assert_eq!(
            convert(NalCodec::H264, &data),
            [
                0, 0, 0, 3, 0x67, 0x42, 0xC0, //
                0, 0, 0, 2, 0x68, 0xCE, //
                0, 0, 0, 6, 0x65, 0x88, 0x00, 0x00, 0x03, 0x01
            ]
        );
    }

    #[test]
    fn access_unit_delimiters_are_dropped() {
        let h264 = [0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x41, 0x9A];
        assert_eq!(convert(NalCodec::H264, &h264), [0, 0, 0, 2, 0x41, 0x9A]);
        // HEVC AUD: type 35 in bits 1-6 of the first header byte (0x46).
        let hevc = [0, 0, 0, 1, 0x46, 0x01, 0x50, 0, 0, 1, 0x26, 0x01, 0xAF];
        assert_eq!(
            convert(NalCodec::Hevc, &hevc),
            [0, 0, 0, 3, 0x26, 0x01, 0xAF]
        );
        // 0x09 is not an AUD for HEVC (type 4).
        assert_eq!(
            convert(NalCodec::Hevc, &[0, 0, 1, 0x09, 0x01]),
            [0, 0, 0, 2, 0x09, 0x01]
        );
    }

    #[test]
    fn trailing_zero_bytes_and_empty_units_are_skipped() {
        let data = [
            0, 0, 1, 0x65, 0xAA, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0x41, 0xBB, 0, 0,
        ];
        assert_eq!(
            convert(NalCodec::H264, &data),
            [0, 0, 0, 2, 0x65, 0xAA, 0, 0, 0, 2, 0x41, 0xBB]
        );
    }

    #[test]
    fn data_without_a_leading_start_code_is_rejected() {
        let mut out = Vec::new();
        assert_eq!(
            annex_b_to_length_prefixed(NalCodec::H264, &[0, 0, 0, 2, 0x65, 0x88], &mut out),
            Err(NalError::NotAnnexB)
        );
        assert_eq!(
            annex_b_to_length_prefixed(NalCodec::H264, &[0x65, 0, 0, 1, 0x65], &mut out),
            Err(NalError::NotAnnexB)
        );
    }

    /// `units` behind start codes and behind 4-byte lengths.
    fn both_framings(units: &[&[u8]]) -> (Vec<u8>, Vec<u8>) {
        let (mut annex_b, mut length_prefixed) = (Vec::new(), Vec::new());
        for unit in units {
            annex_b.extend_from_slice(&[0, 0, 0, 1]);
            annex_b.extend_from_slice(unit);
            length_prefixed.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
            length_prefixed.extend_from_slice(unit);
        }
        (annex_b, length_prefixed)
    }

    /// Ranges left over from an earlier packet: they must not remain.
    fn stale() -> Vec<Range<usize>> {
        vec![0..1, 1..2]
    }

    /// The runs of a length-prefixed packet, one after the other.
    fn joined(codec: NalCodec, data: &[u8]) -> Result<(Vec<u8>, usize), NalError> {
        let mut runs = stale();
        length_prefixed_runs(codec, data, &mut runs)?;
        let mut out = Vec::new();
        for run in &runs {
            assert!(!run.is_empty(), "{runs:?}");
            out.extend_from_slice(&data[run.clone()]);
        }
        Ok((out, runs.len()))
    }

    #[test]
    fn length_prefixed_units_give_the_annex_b_body() {
        // The units, and how many runs are left once delimiters are dropped.
        let cases: [(NalCodec, Vec<&[u8]>, usize); 6] = [
            // Delimiter first, parameter sets, SEI, slice: one run.
            (
                NalCodec::H264,
                vec![
                    &[0x09, 0xF0],
                    &[0x67, 0x42],
                    &[0x68, 0xCE],
                    &[0x06, 5],
                    &[0x65, 0x88],
                ],
                1,
            ),
            // Delimiters between and after slices, filler kept: two runs.
            (
                NalCodec::H264,
                vec![
                    &[0x41, 1],
                    &[0x09, 0xF0],
                    &[0x0C, 0xFF],
                    &[0x41, 2],
                    &[0x09, 0x10],
                ],
                2,
            ),
            // Two delimiters in a row, then one at the end.
            (
                NalCodec::H264,
                vec![&[0x09, 0xF0], &[0x09, 0xF0], &[0x41, 3], &[0x09, 0xF0]],
                1,
            ),
            (
                NalCodec::Hevc,
                vec![
                    &[0x46, 0x01, 0x50],
                    &[0x40, 0x01, 0x0C],
                    &[0x26, 0x01, 0xAF],
                ],
                1,
            ),
            // No delimiter at all.
            (
                NalCodec::Hevc,
                vec![&[0x02, 0x01, 0xD0], &[0x02, 0x01, 0xD1]],
                1,
            ),
            // Only a delimiter: nothing is left.
            (NalCodec::H264, vec![&[0x09, 0xF0]], 0),
        ];
        for (codec, units, run_count) in cases {
            let (annex_b, length_prefixed) = both_framings(&units);
            let (body, runs) = joined(codec, &length_prefixed).unwrap();
            let mut expected = Vec::new();
            annex_b_to_length_prefixed(codec, &annex_b, &mut expected).unwrap();
            assert_eq!(body, expected, "{codec:?} {units:?}");
            assert_eq!(runs, run_count, "{codec:?} {units:?}");
        }
        assert_eq!(joined(NalCodec::H264, &[]), Ok((Vec::new(), 0)));
    }

    #[test]
    fn malformed_length_prefixed_packets_are_rejected_and_leave_no_run() {
        for data in [
            &[0, 0, 0, 0][..],
            &[0, 0, 0, 3, 0x65, 0x88],
            &[0, 0, 0, 1, 0x65, 0, 0],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x65],
            // A delimiter, then a bad length: the run before it is not kept.
            &[0, 0, 0, 1, 0x41, 0, 0, 0, 2, 0x09, 0xF0, 0, 0, 0, 9, 0x41],
        ] {
            let mut runs = stale();
            assert_eq!(
                length_prefixed_runs(NalCodec::H264, data, &mut runs),
                Err(NalError::NotLengthPrefixed),
                "{data:?}"
            );
            assert!(runs.is_empty(), "{data:?}");
        }
    }

    #[test]
    fn configuration_records_declare_their_length_size() {
        let avcc = [1, 0x42, 0xC0, 0x1E, 0xFD, 0xE1];
        assert_eq!(length_size(NalCodec::H264, &avcc), Ok(2));
        let rewritten = with_four_byte_lengths(NalCodec::H264, &avcc).unwrap();
        assert_eq!(length_size(NalCodec::H264, &rewritten), Ok(4));
        let mut hvcc = [0_u8; 23];
        hvcc[0] = 1;
        hvcc[21] = 0b1010_1111;
        assert_eq!(length_size(NalCodec::Hevc, &hvcc), Ok(4));
        assert_eq!(
            length_size(NalCodec::Hevc, &hvcc[..22]),
            Err(NalError::InvalidConfig)
        );
    }

    #[test]
    fn avcc_length_size_is_rewritten_to_four_bytes() {
        let avcc = [1, 0x42, 0xC0, 0x1E, 0xFC, 0xE1, 0, 2, 0x67, 0x42];
        let rewritten = with_four_byte_lengths(NalCodec::H264, &avcc).unwrap();
        assert_eq!(rewritten[4], 0xFF);
        assert_eq!(&rewritten[..4], &avcc[..4]);
        assert_eq!(&rewritten[5..], &avcc[5..]);
        assert_eq!(
            with_four_byte_lengths(NalCodec::H264, &[1, 2, 3]),
            Err(NalError::InvalidConfig)
        );
        assert_eq!(
            with_four_byte_lengths(NalCodec::H264, &[0, 0x42, 0xC0, 0x1E, 0xFC, 0xE1]),
            Err(NalError::InvalidConfig)
        );
    }

    #[test]
    fn hvcc_length_size_keeps_the_other_bits() {
        let mut hvcc = [0_u8; 23];
        hvcc[0] = 1;
        hvcc[21] = 0b1010_1101; // constantFrameRate 2, layers 3, nested 1, size 2
        let rewritten = with_four_byte_lengths(NalCodec::Hevc, &hvcc).unwrap();
        assert_eq!(rewritten[21], 0b1010_1111);
        assert_eq!(
            with_four_byte_lengths(NalCodec::Hevc, &hvcc[..22]),
            Err(NalError::InvalidConfig)
        );
    }
}
