//! H.264 and HEVC bitstream helpers: Annex B splitting, the conversion of
//! Annex B to 4-byte NAL unit lengths (ADR-0051), emulation prevention
//! removal, the parameter-set fields the MP4 configuration records need,
//! and the `avcC` and `hvcC` records themselves, with the fixed part of
//! AV1's `av1C` (ADR-0360, AV1 specification 5.3 and 5.5). Shared by the H.264 and
//! HEVC encoder backends (NVENC, ADR-0018; Media Foundation, ADR-0062).
//!
//! Syntax references: ITU-T H.264 7.3.1 (NAL unit header) and 7.3.2.1.1
//! (sequence parameter set), ITU-T H.265 7.3.1.2 (NAL unit header),
//! 7.3.2.2 (sequence parameter set) and 7.3.3 (`profile_tier_level`), and
//! Annex B of both. Malformed input is rejected, never guessed at.

use std::fmt;

/// Why a bitstream could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitstreamError {
    /// The data does not start with an Annex B start code.
    NoStartCode,
    /// A start code is followed by no NAL unit.
    EmptyNalUnit,
    /// A parameter set ended before a field the parser needs.
    Truncated(&'static str),
    /// A field holds a value the syntax does not allow.
    Invalid(&'static str),
    /// A NAL unit type the configuration record cannot hold.
    UnexpectedNalUnit(u8),
    /// A parameter set is missing from the configuration payload.
    Missing(&'static str),
}

impl fmt::Display for BitstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStartCode => f.write_str("the data does not start with an Annex B start code"),
            Self::EmptyNalUnit => f.write_str("a start code is followed by an empty NAL unit"),
            Self::Truncated(what) => write!(f, "truncated {what}"),
            Self::Invalid(what) => write!(f, "invalid {what}"),
            Self::UnexpectedNalUnit(kind) => {
                write!(f, "NAL unit type {kind} is not a parameter set")
            }
            Self::Missing(what) => write!(f, "no {what} in the parameter sets"),
        }
    }
}

impl std::error::Error for BitstreamError {}

/// Position of the first byte of the next `00 00 01` at or after `from`.
///
/// Looks at every third byte while it is above 1: a start code is
/// `00 00 01`, so a byte above 1 is none of its bytes, and no start code
/// can end on it or on either of the two bytes after it (the scan of
/// FFmpeg's `ff_avc_find_startcode`).
#[must_use]
pub fn find_start_code(data: &[u8], from: usize) -> Option<usize> {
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

/// Split NAL units that each follow their length as a 4-byte big-endian
/// number.
///
/// # Errors
///
/// [`BitstreamError::Truncated`] when a length or a NAL unit runs past the
/// end of `data`, [`BitstreamError::EmptyNalUnit`] for a zero length.
pub fn split_length_prefixed(data: &[u8]) -> Result<Vec<&[u8]>, BitstreamError> {
    let mut units = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let length = data
            .get(at..at + 4)
            .ok_or(BitstreamError::Truncated("NAL unit length"))?;
        let len = u32::from_be_bytes([length[0], length[1], length[2], length[3]]);
        if len == 0 {
            return Err(BitstreamError::EmptyNalUnit);
        }
        let unit = usize::try_from(len)
            .ok()
            .and_then(|len| data.get(at + 4..at + 4 + len))
            .ok_or(BitstreamError::Truncated("NAL unit"))?;
        units.push(unit);
        at += 4 + unit.len();
    }
    Ok(units)
}

/// Split an Annex B byte stream into NAL units, without their start
/// codes. Zero bytes before a start code (the `zero_byte` of a 4-byte
/// start code, `trailing_zero_8bits`) are not part of any NAL unit: a NAL
/// unit never ends with a zero byte (H.264 and H.265 7.4.2).
pub fn split_annex_b(data: &[u8]) -> Result<Vec<&[u8]>, BitstreamError> {
    let first = find_start_code(data, 0).ok_or(BitstreamError::NoStartCode)?;
    if data[..first].iter().any(|&byte| byte != 0) {
        return Err(BitstreamError::NoStartCode);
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
            return Err(BitstreamError::EmptyNalUnit);
        }
        units.push(unit);
        match next {
            Some(position) => start = position + 3,
            None => return Ok(units),
        }
    }
}

/// The raw byte sequence payload of a NAL unit: every
/// `emulation_prevention_three_byte` (a `03` after two zero bytes)
/// removed.
#[must_use]
pub fn remove_emulation_prevention(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &byte in unit {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        out.push(byte);
        zeros = if byte == 0 { zeros + 1 } else { 0 };
    }
    out
}

/// `nal_unit_type` of an H.264 NAL unit.
#[must_use]
pub fn h264_nal_type(unit: &[u8]) -> u8 {
    unit.first().map_or(0, |header| header & 0x1F)
}

/// `nal_unit_type` of an HEVC NAL unit.
#[must_use]
pub fn hevc_nal_type(unit: &[u8]) -> u8 {
    unit.first().map_or(0, |header| (header >> 1) & 0x3F)
}

/// H.264 NAL unit types used here.
pub mod h264_nal {
    /// Coded slice of an IDR picture.
    pub const IDR: u8 = 5;
    /// Supplemental enhancement information.
    pub const SEI: u8 = 6;
    /// Sequence parameter set.
    pub const SPS: u8 = 7;
    /// Picture parameter set.
    pub const PPS: u8 = 8;
    /// Access unit delimiter.
    pub const AUD: u8 = 9;
}

/// HEVC NAL unit types used here.
pub mod hevc_nal {
    /// Video parameter set.
    pub const VPS: u8 = 32;
    /// Sequence parameter set.
    pub const SPS: u8 = 33;
    /// Picture parameter set.
    pub const PPS: u8 = 34;
    /// Access unit delimiter.
    pub const AUD: u8 = 35;
}

/// The payload of the first sequence header OBU of `data`, AV1 OBUs in the
/// low-overhead format.
fn av1_sequence_header(data: &[u8]) -> Result<&[u8], BitstreamError> {
    const SEQUENCE_HEADER: u8 = 1;
    let truncated = || BitstreamError::Truncated("OBU");
    let mut rest = data;
    while let Some((&header, after)) = rest.split_first() {
        if header & 0x80 != 0 {
            return Err(BitstreamError::Invalid("OBU header"));
        }
        // The extension byte, then the size as LEB128, when there are.
        rest = after
            .get(usize::from(header & 0x04 != 0)..)
            .ok_or_else(truncated)?;
        let mut size = rest.len();
        if header & 0x02 != 0 {
            size = 0;
            let mut shift = 0;
            loop {
                let (&byte, after) = rest.split_first().ok_or_else(truncated)?;
                rest = after;
                size |= usize::from(byte & 0x7F) << shift;
                if byte & 0x80 == 0 {
                    break;
                }
                shift += 7;
                // No sequence header is as large as four such bytes say.
                if shift > 21 {
                    return Err(BitstreamError::Invalid("OBU size"));
                }
            }
        }
        let payload = rest.get(..size).ok_or_else(truncated)?;
        if (header >> 3) & 0x0F == SEQUENCE_HEADER {
            return Ok(payload);
        }
        rest = &rest[size..];
    }
    Err(BitstreamError::Missing("sequence header"))
}

/// The four fixed bytes of the `av1C` record (AV1 Codec ISO Media File
/// Format Binding, 2.3) for a Main profile, 8-bit, 4:2:0 stream whose
/// sequence header OBU is in `sequence_header`. `configOBUs` is left out:
/// the muxers and the streams append the sequence header of the first
/// key frame.
///
/// # Errors
///
/// When there is no sequence header, it is cut short, or it is of another
/// profile.
pub fn av1_decoder_configuration(sequence_header: &[u8]) -> Result<Vec<u8>, BitstreamError> {
    let mut bits = BitReader::new(av1_sequence_header(sequence_header)?, "sequence header");
    if bits.bits(3)? != 0 {
        return Err(BitstreamError::Invalid("AV1 profile"));
    }
    // still_picture
    bits.skip(1)?;
    let reduced = bits.bit()? != 0;
    if !reduced {
        // timing_info_present_flag
        if bits.bit()? != 0 {
            // num_units_in_display_tick, time_scale
            bits.skip(64)?;
            // equal_picture_interval
            if bits.bit()? != 0 {
                bits.ue()?;
            }
            // decoder_model_info_present_flag
            if bits.bit()? != 0 {
                bits.skip(5 + 32 + 5 + 5)?;
            }
        }
        // initial_display_delay_present_flag, operating_points_cnt_minus_1,
        // operating_point_idc[0]
        bits.skip(1 + 5 + 12)?;
    }
    let level = bits.bits(5)?;
    let tier = if !reduced && level > 7 {
        bits.bit()?
    } else {
        0
    };
    let byte = |value: u32| u8::try_from(value).unwrap_or(u8::MAX);
    Ok(vec![
        // marker and version
        0x81,
        // seq_profile 0, seq_level_idx_0
        byte(level),
        // seq_tier_0, 8 bits, not monochrome, subsampled both ways, the
        // chroma position unknown
        byte(tier << 7) | 0b0000_1100,
        0,
    ])
}

/// Reads bits most significant first, with Exp-Golomb codes.
struct BitReader<'a> {
    data: &'a [u8],
    position: usize,
    what: &'static str,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], what: &'static str) -> Self {
        Self {
            data,
            position: 0,
            what,
        }
    }

    fn bit(&mut self) -> Result<u32, BitstreamError> {
        let byte = self
            .data
            .get(self.position / 8)
            .ok_or(BitstreamError::Truncated(self.what))?;
        let bit = (byte >> (7 - self.position % 8)) & 1;
        self.position += 1;
        Ok(u32::from(bit))
    }

    fn bits(&mut self, count: u32) -> Result<u32, BitstreamError> {
        debug_assert!(count <= 32);
        let mut value = 0_u64;
        for _ in 0..count {
            value = (value << 1) | u64::from(self.bit()?);
        }
        Ok(u32::try_from(value).unwrap_or(u32::MAX))
    }

    fn skip(&mut self, count: usize) -> Result<(), BitstreamError> {
        let end = self.position + count;
        if end > self.data.len() * 8 {
            return Err(BitstreamError::Truncated(self.what));
        }
        self.position = end;
        Ok(())
    }

    /// `ue(v)`: unsigned Exp-Golomb, at most 32 bits of value.
    fn ue(&mut self) -> Result<u32, BitstreamError> {
        let mut leading_zeros = 0;
        while self.bit()? == 0 {
            leading_zeros += 1;
            if leading_zeros > 31 {
                return Err(BitstreamError::Invalid("Exp-Golomb code"));
            }
        }
        let suffix = self.bits(leading_zeros)?;
        Ok(((1_u64 << leading_zeros) - 1 + u64::from(suffix))
            .try_into()
            .unwrap_or(u32::MAX))
    }
}

/// The fields of an H.264 sequence parameter set the `avcC` record uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvcSps {
    /// `profile_idc`: 66 Baseline, 77 Main, 100 High, …
    pub profile_idc: u8,
    /// The byte of `constraint_set0_flag` to `reserved_zero_2bits`.
    pub constraint_flags: u8,
    /// `level_idc`: ten times the level number.
    pub level_idc: u8,
    /// `chroma_format_idc`: 1 for 4:2:0.
    pub chroma_format_idc: u32,
    /// `bit_depth_luma_minus8`.
    pub bit_depth_luma_minus8: u32,
    /// `bit_depth_chroma_minus8`.
    pub bit_depth_chroma_minus8: u32,
}

/// Profiles whose SPS carries `chroma_format_idc` and bit depths
/// (H.264 7.3.2.1.1).
const AVC_PROFILES_WITH_CHROMA_INFO: [u8; 13] =
    [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

/// Parse the start of an H.264 SPS NAL unit (header included).
pub fn parse_avc_sps(unit: &[u8]) -> Result<AvcSps, BitstreamError> {
    if h264_nal_type(unit) != h264_nal::SPS {
        return Err(BitstreamError::Invalid("H.264 SPS NAL unit type"));
    }
    let rbsp = remove_emulation_prevention(&unit[1..]);
    let mut reader = BitReader::new(&rbsp, "H.264 SPS");
    let profile_idc = to_u8(reader.bits(8)?);
    let constraint_flags = to_u8(reader.bits(8)?);
    let level_idc = to_u8(reader.bits(8)?);
    let _seq_parameter_set_id = reader.ue()?;
    let mut sps = AvcSps {
        profile_idc,
        constraint_flags,
        level_idc,
        chroma_format_idc: 1,
        bit_depth_luma_minus8: 0,
        bit_depth_chroma_minus8: 0,
    };
    if AVC_PROFILES_WITH_CHROMA_INFO.contains(&profile_idc) {
        sps.chroma_format_idc = reader.ue()?;
        if sps.chroma_format_idc > 3 {
            return Err(BitstreamError::Invalid("H.264 chroma_format_idc"));
        }
        if sps.chroma_format_idc == 3 {
            let _separate_colour_plane_flag = reader.bit()?;
        }
        sps.bit_depth_luma_minus8 = reader.ue()?;
        sps.bit_depth_chroma_minus8 = reader.ue()?;
        if sps.bit_depth_luma_minus8 > 6 || sps.bit_depth_chroma_minus8 > 6 {
            return Err(BitstreamError::Invalid("H.264 bit depth"));
        }
    }
    Ok(sps)
}

/// The fields of an HEVC sequence parameter set the `hvcC` record uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HevcSps {
    /// `general_profile_space` to `general_level_idc`: the 12 bytes the
    /// `hvcC` record copies.
    pub general_profile_tier_level: [u8; 12],
    /// `sps_max_sub_layers_minus1`.
    pub max_sub_layers_minus1: u8,
    /// `sps_temporal_id_nesting_flag`.
    pub temporal_id_nesting: bool,
    /// `chroma_format_idc`: 1 for 4:2:0.
    pub chroma_format_idc: u32,
    /// Picture width once the conformance window is applied.
    pub width: u32,
    /// Picture height once the conformance window is applied.
    pub height: u32,
    /// `bit_depth_luma_minus8`.
    pub bit_depth_luma_minus8: u32,
    /// `bit_depth_chroma_minus8`.
    pub bit_depth_chroma_minus8: u32,
}

impl HevcSps {
    /// `general_profile_idc`: 1 Main, 2 Main 10, …
    #[must_use]
    pub fn profile_idc(&self) -> u8 {
        self.general_profile_tier_level[0] & 0x1F
    }

    /// `general_level_idc`: thirty times the level number.
    #[must_use]
    pub fn level_idc(&self) -> u8 {
        self.general_profile_tier_level[11]
    }
}

/// Parse the start of an HEVC SPS NAL unit (header included).
pub fn parse_hevc_sps(unit: &[u8]) -> Result<HevcSps, BitstreamError> {
    if hevc_nal_type(unit) != hevc_nal::SPS || unit.len() < 2 {
        return Err(BitstreamError::Invalid("HEVC SPS NAL unit type"));
    }
    let rbsp = remove_emulation_prevention(&unit[2..]);
    let mut reader = BitReader::new(&rbsp, "HEVC SPS");
    let _sps_video_parameter_set_id = reader.bits(4)?;
    let max_sub_layers_minus1 = to_u8(reader.bits(3)?);
    if max_sub_layers_minus1 > 6 {
        return Err(BitstreamError::Invalid("HEVC sps_max_sub_layers_minus1"));
    }
    let temporal_id_nesting = reader.bit()? == 1;
    // The reader is byte-aligned here: the general profile, tier and level
    // are the next 12 bytes.
    let general_profile_tier_level: [u8; 12] = rbsp
        .get(1..13)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(BitstreamError::Truncated("HEVC profile_tier_level"))?;
    reader.skip(96)?;
    let sub_layers = usize::from(max_sub_layers_minus1);
    let mut present = Vec::with_capacity(sub_layers);
    for _ in 0..sub_layers {
        let profile = reader.bit()? == 1;
        let level = reader.bit()? == 1;
        present.push((profile, level));
    }
    if sub_layers > 0 {
        // reserved_zero_2bits up to eight sub-layers.
        reader.skip(2 * (8 - sub_layers))?;
    }
    for (profile, level) in present {
        if profile {
            reader.skip(88)?;
        }
        if level {
            reader.skip(8)?;
        }
    }
    let _sps_seq_parameter_set_id = reader.ue()?;
    let chroma_format_idc = reader.ue()?;
    if chroma_format_idc > 3 {
        return Err(BitstreamError::Invalid("HEVC chroma_format_idc"));
    }
    if chroma_format_idc == 3 {
        let _separate_colour_plane_flag = reader.bit()?;
    }
    let coded_width = reader.ue()?;
    let coded_height = reader.ue()?;
    let (mut crop_x, mut crop_y) = (0_u32, 0_u32);
    if reader.bit()? == 1 {
        let (sub_width, sub_height) = match chroma_format_idc {
            1 => (2, 2),
            2 => (2, 1),
            _ => (1, 1),
        };
        let left = reader.ue()?;
        let right = reader.ue()?;
        let top = reader.ue()?;
        let bottom = reader.ue()?;
        crop_x = left.saturating_add(right).saturating_mul(sub_width);
        crop_y = top.saturating_add(bottom).saturating_mul(sub_height);
    }
    let bit_depth_luma_minus8 = reader.ue()?;
    let bit_depth_chroma_minus8 = reader.ue()?;
    if bit_depth_luma_minus8 > 8 || bit_depth_chroma_minus8 > 8 {
        return Err(BitstreamError::Invalid("HEVC bit depth"));
    }
    Ok(HevcSps {
        general_profile_tier_level,
        max_sub_layers_minus1,
        temporal_id_nesting,
        chroma_format_idc,
        width: coded_width
            .checked_sub(crop_x)
            .ok_or(BitstreamError::Invalid("HEVC conformance window"))?,
        height: coded_height
            .checked_sub(crop_y)
            .ok_or(BitstreamError::Invalid("HEVC conformance window"))?,
        bit_depth_luma_minus8,
        bit_depth_chroma_minus8,
    })
}

fn to_u8(value: u32) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

fn put_parameter_set(out: &mut Vec<u8>, unit: &[u8]) -> Result<(), BitstreamError> {
    let len = u16::try_from(unit.len())
        .map_err(|_| BitstreamError::Invalid("parameter set larger than 65535 bytes"))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(unit);
    Ok(())
}

/// Profiles whose `avcC` record carries the chroma format and bit depths
/// (ISO/IEC 14496-15 `AVCDecoderConfigurationRecord`).
const AVCC_PROFILES_WITH_EXTENSION: [u8; 4] = [100, 110, 122, 144];

/// The `AVCDecoderConfigurationRecord` (`avcC` body) for the SPS and PPS
/// NAL units of `parameter_sets`, an Annex B stream. Samples will carry
/// 4-byte lengths (`lengthSizeMinusOne = 3`).
pub fn avc_decoder_configuration(parameter_sets: &[u8]) -> Result<Vec<u8>, BitstreamError> {
    let mut sps_units = Vec::new();
    let mut pps_units = Vec::new();
    for unit in split_annex_b(parameter_sets)? {
        match h264_nal_type(unit) {
            h264_nal::SPS => sps_units.push(unit),
            h264_nal::PPS => pps_units.push(unit),
            other => return Err(BitstreamError::UnexpectedNalUnit(other)),
        }
    }
    let first = *sps_units.first().ok_or(BitstreamError::Missing("SPS"))?;
    if pps_units.is_empty() {
        return Err(BitstreamError::Missing("PPS"));
    }
    if sps_units.len() > 31 || pps_units.len() > 255 {
        return Err(BitstreamError::Invalid("number of parameter sets"));
    }
    let sps = parse_avc_sps(first)?;
    let mut out = vec![
        1,
        sps.profile_idc,
        sps.constraint_flags,
        sps.level_idc,
        0xFC | 3,
        0xE0 | to_u8(u32::try_from(sps_units.len()).unwrap_or(31)),
    ];
    for unit in &sps_units {
        put_parameter_set(&mut out, unit)?;
    }
    out.push(to_u8(u32::try_from(pps_units.len()).unwrap_or(255)));
    for unit in &pps_units {
        put_parameter_set(&mut out, unit)?;
    }
    if AVCC_PROFILES_WITH_EXTENSION.contains(&sps.profile_idc) {
        out.push(0xFC | to_u8(sps.chroma_format_idc));
        out.push(0xF8 | to_u8(sps.bit_depth_luma_minus8));
        out.push(0xF8 | to_u8(sps.bit_depth_chroma_minus8));
        out.push(0); // numOfSequenceParameterSetExt
    }
    Ok(out)
}

/// The `HEVCDecoderConfigurationRecord` (`hvcC` body) for the VPS, SPS
/// and PPS NAL units of `parameter_sets`, an Annex B stream.
///
/// - Every array is marked complete: an `hvc1` sample entry keeps every
///   parameter set in the record, none in the samples.
/// - `min_spatial_segmentation_idc`, `parallelismType`, `avgFrameRate`
///   and `constantFrameRate` are 0: unknown, which the record allows.
/// - Samples will carry 4-byte lengths (`lengthSizeMinusOne = 3`).
pub fn hevc_decoder_configuration(parameter_sets: &[u8]) -> Result<Vec<u8>, BitstreamError> {
    let mut arrays: [(u8, Vec<&[u8]>); 3] = [
        (hevc_nal::VPS, Vec::new()),
        (hevc_nal::SPS, Vec::new()),
        (hevc_nal::PPS, Vec::new()),
    ];
    for unit in split_annex_b(parameter_sets)? {
        let kind = hevc_nal_type(unit);
        let array = arrays
            .iter_mut()
            .find(|(array_kind, _)| *array_kind == kind)
            .ok_or(BitstreamError::UnexpectedNalUnit(kind))?;
        array.1.push(unit);
    }
    for ((_, units), name) in arrays.iter().zip(["VPS", "SPS", "PPS"]) {
        if units.is_empty() {
            return Err(BitstreamError::Missing(name));
        }
    }
    let sps = parse_hevc_sps(arrays[1].1[0])?;
    let mut out = Vec::with_capacity(64);
    out.push(1);
    out.extend_from_slice(&sps.general_profile_tier_level);
    out.extend_from_slice(&[0xF0, 0x00]); // min_spatial_segmentation_idc 0
    out.push(0xFC); // parallelismType 0
    out.push(0xFC | to_u8(sps.chroma_format_idc));
    out.push(0xF8 | to_u8(sps.bit_depth_luma_minus8));
    out.push(0xF8 | to_u8(sps.bit_depth_chroma_minus8));
    out.extend_from_slice(&[0, 0]); // avgFrameRate
    out.push(((sps.max_sub_layers_minus1 + 1) << 3) | (u8::from(sps.temporal_id_nesting) << 2) | 3);
    out.push(3); // numOfArrays
    for (kind, units) in &arrays {
        out.push(0x80 | kind); // array_completeness 1
        let count = u16::try_from(units.len())
            .map_err(|_| BitstreamError::Invalid("number of parameter sets"))?;
        out.extend_from_slice(&count.to_be_bytes());
        for unit in units {
            put_parameter_set(&mut out, unit)?;
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes bits most significant first, with Exp-Golomb codes, for
    /// building parameter sets in tests.
    #[derive(Default)]
    pub(crate) struct BitWriter {
        bytes: Vec<u8>,
        bits: usize,
    }

    impl BitWriter {
        pub(crate) fn bits(&mut self, count: u32, value: u32) -> &mut Self {
            for shift in (0..count).rev() {
                if self.bits.is_multiple_of(8) {
                    self.bytes.push(0);
                }
                let bit = u8::try_from((value >> shift) & 1).unwrap();
                *self.bytes.last_mut().unwrap() |= bit << (7 - self.bits % 8);
                self.bits += 1;
            }
            self
        }

        pub(crate) fn ue(&mut self, value: u32) -> &mut Self {
            let coded = u64::from(value) + 1;
            let length = 64 - coded.leading_zeros();
            self.bits(length - 1, 0);
            for shift in (0..length).rev() {
                self.bits(1, u32::try_from((coded >> shift) & 1).unwrap());
            }
            self
        }

        /// `rbsp_trailing_bits`, then emulation prevention.
        pub(crate) fn finish(&mut self) -> Vec<u8> {
            self.bits(1, 1);
            while !self.bits.is_multiple_of(8) {
                self.bits(1, 0);
            }
            add_emulation_prevention(&self.bytes)
        }
    }

    pub(crate) fn add_emulation_prevention(rbsp: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(rbsp.len() + 4);
        let mut zeros = 0;
        for &byte in rbsp {
            if zeros >= 2 && byte <= 3 {
                out.push(3);
                zeros = 0;
            }
            out.push(byte);
            zeros = if byte == 0 { zeros + 1 } else { 0 };
        }
        out
    }

    /// An H.264 SPS NAL unit up to the bit depths (the rest of a real SPS
    /// is not read).
    pub(crate) fn avc_sps(profile: u8, level: u8, chroma: u32, depth: u32) -> Vec<u8> {
        let mut writer = BitWriter::default();
        writer
            .bits(8, u32::from(profile))
            .bits(8, 0)
            .bits(8, u32::from(level))
            .ue(0);
        if AVC_PROFILES_WITH_CHROMA_INFO.contains(&profile) {
            writer.ue(chroma).ue(depth).ue(depth);
        }
        writer.ue(4); // log2_max_frame_num_minus4, not parsed
        let mut unit = vec![0x67];
        unit.extend(writer.finish());
        unit
    }

    /// An HEVC SPS NAL unit with `sub_layers` sub-layers (each with
    /// profile and level present), a 1920x1088 coded size cropped to 1080,
    /// 4:2:0 and `depth` extra bits.
    pub(crate) fn hevc_sps(sub_layers: u8, depth: u32) -> Vec<u8> {
        let mut writer = BitWriter::default();
        writer
            .bits(4, 0)
            .bits(3, u32::from(sub_layers))
            .bits(1, 1)
            // general: space 0, tier 0, profile 1 (Main), compatibility
            // flags for profiles 1 and 2, progressive and frame-only, level
            // 120 (4.0).
            .bits(8, 0x01)
            .bits(32, 0x6000_0000)
            .bits(32, 0x9000_0000)
            .bits(16, 0)
            .bits(8, 120);
        for _ in 0..sub_layers {
            writer.bits(1, 1).bits(1, 1);
        }
        if sub_layers > 0 {
            for _ in sub_layers..8 {
                writer.bits(2, 0);
            }
        }
        for _ in 0..sub_layers {
            writer.bits(32, 0).bits(32, 0).bits(24, 0).bits(8, 90);
        }
        writer
            .ue(0) // sps_seq_parameter_set_id
            .ue(1) // chroma_format_idc
            .ue(1920)
            .ue(1088)
            .bits(1, 1) // conformance window: bottom 4 chroma rows = 8 lines
            .ue(0)
            .ue(0)
            .ue(0)
            .ue(4)
            .ue(depth)
            .ue(depth)
            .ue(4); // log2_max_pic_order_cnt_lsb_minus4, not parsed
        let mut unit = vec![0x42, 0x01];
        unit.extend(writer.finish());
        unit
    }

    fn annex_b(units: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        for (index, unit) in units.iter().enumerate() {
            if index % 2 == 0 {
                out.extend_from_slice(&[0, 0, 0, 1]);
            } else {
                out.extend_from_slice(&[0, 0, 1]);
            }
            out.extend_from_slice(unit);
        }
        out
    }

    #[test]
    fn annex_b_streams_split_on_three_and_four_byte_start_codes() {
        let stream = [
            0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 0, 1, 0x65, 4, 0, 0,
        ];
        let units = split_annex_b(&stream).unwrap();
        assert_eq!(
            units,
            vec![&[0x67, 1, 2][..], &[0x68, 3][..], &[0x65, 4][..]]
        );
        assert_eq!(split_annex_b(&[0x67, 1]), Err(BitstreamError::NoStartCode));
        assert_eq!(
            split_annex_b(&[5, 0, 0, 1, 0x67]),
            Err(BitstreamError::NoStartCode)
        );
        assert_eq!(
            split_annex_b(&[0, 0, 1, 0, 0, 1, 0x67]),
            Err(BitstreamError::EmptyNalUnit)
        );
    }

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

    /// The skipping scan finds the same start codes as a byte-by-byte one.
    #[test]
    fn the_start_code_scan_matches_a_plain_search() {
        let plain = |data: &[u8], from: usize| {
            data.get(from..)?
                .windows(3)
                .position(|window| window == [0, 0, 1])
                .map(|position| position + from)
        };
        let mut random = Random(0x2545_F491);
        for _ in 0..3_000 {
            let len = random.below(48);
            let data: Vec<u8> = (0..len).map(|_| random.byte()).collect();
            for from in 0..=len + 1 {
                assert_eq!(
                    find_start_code(&data, from),
                    plain(&data, from),
                    "{data:?} from {from}"
                );
            }
        }
    }

    #[test]
    fn length_prefixed_units_are_split_and_checked() {
        assert_eq!(
            split_length_prefixed(&[0, 0, 0, 2, 0x65, 1, 0, 0, 0, 1, 0x41]).unwrap(),
            vec![&[0x65, 1][..], &[0x41][..]]
        );
        assert_eq!(split_length_prefixed(&[]).unwrap(), Vec::<&[u8]>::new());
        assert_eq!(
            split_length_prefixed(&[0, 0, 0, 0]),
            Err(BitstreamError::EmptyNalUnit)
        );
        assert!(split_length_prefixed(&[0, 0, 0, 3, 0x65]).is_err());
        assert!(split_length_prefixed(&[0, 0, 0, 1, 0x65, 0]).is_err());
    }

    #[test]
    fn emulation_prevention_bytes_are_removed() {
        assert_eq!(
            remove_emulation_prevention(&[1, 0, 0, 3, 0, 0, 0, 3, 1, 0, 0, 3]),
            vec![1, 0, 0, 0, 0, 0, 1, 0, 0]
        );
        // A 03 that does not follow two zeros stays.
        assert_eq!(remove_emulation_prevention(&[0, 3, 0, 3]), vec![0, 3, 0, 3]);
        let rbsp = [0, 0, 0, 0, 1, 0, 0, 2, 0, 0, 3, 7];
        assert_eq!(
            remove_emulation_prevention(&add_emulation_prevention(&rbsp)),
            rbsp
        );
    }

    #[test]
    fn exp_golomb_codes_round_trip() {
        let values = [0, 1, 2, 3, 7, 8, 254, 255, 1920, 65_535, 1 << 20];
        let mut writer = BitWriter::default();
        for value in values {
            writer.ue(value);
        }
        let bytes = writer.bytes.clone();
        let mut reader = BitReader::new(&bytes, "test");
        for value in values {
            assert_eq!(reader.ue().unwrap(), value);
        }
        let mut overlong = BitReader::new(&[0, 0, 0, 0, 0], "test");
        assert!(overlong.ue().is_err());
    }

    #[test]
    fn high_profile_sps_fields_are_parsed() {
        let sps = parse_avc_sps(&avc_sps(100, 42, 1, 0)).unwrap();
        assert_eq!(
            sps,
            AvcSps {
                profile_idc: 100,
                constraint_flags: 0,
                level_idc: 42,
                chroma_format_idc: 1,
                bit_depth_luma_minus8: 0,
                bit_depth_chroma_minus8: 0,
            }
        );
        let main = parse_avc_sps(&avc_sps(77, 31, 9, 9)).unwrap();
        assert_eq!((main.profile_idc, main.chroma_format_idc), (77, 1));
        assert!(parse_avc_sps(&avc_sps(100, 42, 4, 0)).is_err());
        assert!(parse_avc_sps(&[0x68, 0x00]).is_err());
        assert!(parse_avc_sps(&[0x67, 100]).is_err());
    }

    #[test]
    fn avcc_records_carry_profile_level_and_parameter_sets() {
        let sps = avc_sps(100, 42, 1, 0);
        let pps = [0x68, 0xCE, 0x3C, 0x80];
        let record = avc_decoder_configuration(&annex_b(&[&sps, &pps])).unwrap();
        let mut expected = vec![1, 100, 0, 42, 0xFF, 0xE1];
        expected.extend_from_slice(&u16::try_from(sps.len()).unwrap().to_be_bytes());
        expected.extend_from_slice(&sps);
        expected.extend_from_slice(&[1, 0, 4]);
        expected.extend_from_slice(&pps);
        expected.extend_from_slice(&[0xFD, 0xF8, 0xF8, 0]);
        assert_eq!(record, expected);

        // Main profile: no chroma and bit depth extension.
        let main = avc_decoder_configuration(&annex_b(&[&avc_sps(77, 31, 1, 0), &pps])).unwrap();
        assert_eq!(&main[..6], &[1, 77, 0, 31, 0xFF, 0xE1]);
        assert_eq!(main.len(), 6 + 2 + avc_sps(77, 31, 1, 0).len() + 1 + 2 + 4);

        assert_eq!(
            avc_decoder_configuration(&annex_b(&[&pps])),
            Err(BitstreamError::Missing("SPS"))
        );
        assert_eq!(
            avc_decoder_configuration(&annex_b(&[&sps])),
            Err(BitstreamError::Missing("PPS"))
        );
        assert_eq!(
            avc_decoder_configuration(&annex_b(&[&sps, &pps, &[0x65, 0x88]])),
            Err(BitstreamError::UnexpectedNalUnit(5))
        );
    }

    #[test]
    fn hevc_sps_fields_are_parsed_with_and_without_sub_layers() {
        for sub_layers in [0, 2] {
            let sps = parse_hevc_sps(&hevc_sps(sub_layers, 0)).unwrap();
            assert_eq!(sps.max_sub_layers_minus1, sub_layers);
            assert!(sps.temporal_id_nesting);
            assert_eq!(sps.profile_idc(), 1);
            assert_eq!(sps.level_idc(), 120);
            assert_eq!(
                sps.general_profile_tier_level,
                [0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 120]
            );
            assert_eq!(sps.chroma_format_idc, 1);
            assert_eq!((sps.width, sps.height), (1920, 1080));
            assert_eq!(sps.bit_depth_luma_minus8, 0);
        }
        assert_eq!(
            parse_hevc_sps(&hevc_sps(0, 2))
                .unwrap()
                .bit_depth_chroma_minus8,
            2
        );
        assert!(parse_hevc_sps(&[0x44, 0x01, 0]).is_err());
        assert!(parse_hevc_sps(&hevc_sps(0, 0)[..8]).is_err());
    }

    #[test]
    fn hvcc_records_carry_the_profile_tier_level_and_three_arrays() {
        let vps = [0x40, 0x01, 0x0C, 0x01];
        let sps = hevc_sps(0, 0);
        let pps = [0x44, 0x01, 0xC1, 0x72];
        let record = hevc_decoder_configuration(&annex_b(&[&vps, &sps, &pps])).unwrap();
        let mut expected = vec![1, 0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 120];
        expected.extend_from_slice(&[0xF0, 0x00, 0xFC, 0xFD, 0xF8, 0xF8, 0, 0]);
        // One temporal layer, nested, 4-byte lengths; three arrays.
        expected.extend_from_slice(&[0x0F, 3]);
        for (kind, unit) in [(32_u8, &vps[..]), (33, &sps[..]), (34, &pps[..])] {
            expected.push(0x80 | kind);
            expected.extend_from_slice(&[0, 1]);
            expected.extend_from_slice(&u16::try_from(unit.len()).unwrap().to_be_bytes());
            expected.extend_from_slice(unit);
        }
        assert_eq!(record, expected);

        let layered = hevc_decoder_configuration(&annex_b(&[&vps, &hevc_sps(2, 0), &pps])).unwrap();
        assert_eq!(layered[21], (3 << 3) | 0x04 | 3);

        assert_eq!(
            hevc_decoder_configuration(&annex_b(&[&sps, &pps])),
            Err(BitstreamError::Missing("VPS"))
        );
        assert_eq!(
            hevc_decoder_configuration(&annex_b(&[&vps, &sps, &pps, &[0x4E, 0x01, 5]])),
            Err(BitstreamError::UnexpectedNalUnit(39))
        );
    }

    /// A sequence header OBU of `level` and `tier` behind a temporal
    /// delimiter, its timing information written when `timed`.
    fn av1_header(level: u32, tier: u32, timed: bool) -> Vec<u8> {
        let mut bits = BitWriter::default();
        // Main profile, not a still picture, not reduced.
        bits.bits(3, 0).bits(1, 0).bits(1, 0);
        bits.bits(1, u32::from(timed));
        if timed {
            // One unit in 60, equal intervals of one tick, a decoder model.
            bits.bits(32, 1).bits(32, 60).bits(1, 1).bits(1, 1);
            bits.bits(1, 1).bits(5, 9).bits(32, 1).bits(5, 9).bits(5, 9);
        }
        bits.bits(1, 0).bits(5, 0).bits(12, 0).bits(5, level);
        if level > 7 {
            bits.bits(1, tier);
        }
        // What follows is not read.
        bits.bits(16, 0xFFFF);
        let payload = bits.bytes.clone();
        let mut data = vec![0x12, 0, 0x0A, u8::try_from(payload.len()).unwrap()];
        data.extend(payload);
        data
    }

    #[test]
    fn the_av1_record_says_the_level_and_tier_of_the_sequence_header() {
        for timed in [false, true] {
            for (level, tier, second, third) in [
                (5, 0, 5, 0x0C),
                (9, 0, 9, 0x0C),
                (13, 1, 13, 0x8C),
                (31, 0, 31, 0x0C),
            ] {
                assert_eq!(
                    av1_decoder_configuration(&av1_header(level, tier, timed)),
                    Ok(vec![0x81, second, third, 0]),
                    "level {level}, timed {timed}"
                );
            }
        }
    }

    #[test]
    fn a_sequence_header_that_cannot_be_read_is_refused() {
        let missing = av1_decoder_configuration(&[0x12, 0]);
        assert_eq!(missing, Err(BitstreamError::Missing("sequence header")));
        let whole = av1_header(9, 0, false);
        for cut in 3..whole.len() {
            assert!(av1_decoder_configuration(&whole[..cut]).is_err(), "{cut}");
        }
        // High profile, and a size that never ends.
        assert!(av1_decoder_configuration(&[0x0A, 4, 0x20, 0, 0, 0]).is_err());
        assert!(av1_decoder_configuration(&[0x0A, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]).is_err());
        assert!(av1_decoder_configuration(&[0x8A, 0]).is_err());
    }
}
