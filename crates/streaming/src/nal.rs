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
