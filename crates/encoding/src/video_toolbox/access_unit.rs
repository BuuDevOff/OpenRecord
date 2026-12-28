//! The encoder's length-prefixed access units as the Annex B ones the
//! rest of the program takes (ADR-0386).
//!
//! VideoToolbox writes each NAL unit after its length and keeps the
//! parameter sets out of the packets, in the format description. The
//! packets this backend hands out are those of `media_foundation`: start
//! codes, and the parameter sets in front of every keyframe, so a stream
//! can be entered at any of them. Pure, so it is tested on every platform.

use openrecord_application::ports::encoding::VideoCodec;
use openrecord_media_core::bitstream::{
    avc_decoder_configuration, h264_nal, h264_nal_type, hevc_decoder_configuration, hevc_nal,
    hevc_nal_type, remove_emulation_prevention, split_length_prefixed, BitstreamError,
};

const START_CODE: [u8; 4] = [0, 0, 0, 1];

/// The first and last NAL unit types of HEVC pictures a decoder can start
/// from (BLA, IDR and CRA, H.265 table 7-1; 22 and 23 are reserved).
const HEVC_RANDOM_ACCESS: std::ops::RangeInclusive<u8> = 16..=21;

/// Whether `unit` is a parameter set of `codec`.
fn is_parameter_set(codec: VideoCodec, unit: &[u8]) -> bool {
    match codec {
        VideoCodec::Hevc => matches!(
            hevc_nal_type(unit),
            hevc_nal::VPS | hevc_nal::SPS | hevc_nal::PPS
        ),
        _ => matches!(h264_nal_type(unit), h264_nal::SPS | h264_nal::PPS),
    }
}

/// Whether `unit` is a slice of a picture a decoder can start from.
fn is_random_access(codec: VideoCodec, unit: &[u8]) -> bool {
    match codec {
        VideoCodec::Hevc => HEVC_RANDOM_ACCESS.contains(&hevc_nal_type(unit)),
        _ => h264_nal_type(unit) == h264_nal::IDR,
    }
}

/// Make the HEVC parameter sets `sets` say at least the level `least`
/// (`general_level_idc`), which a decoder of a higher level reads as well.
/// One too short to have a level stays as it is.
pub fn raise_hevc_level(sets: &mut [Vec<u8>], least: u8) {
    for set in sets {
        // The level is the last byte of the 12 of `profile_tier_level`,
        // after the two of the NAL unit header and the first fields: four
        // bytes of a VPS, one of an SPS (H.265 7.3.2.1, 7.3.2.2, 7.3.3).
        let at = match hevc_nal_type(set) {
            hevc_nal::VPS => 2 + 4 + 11,
            hevc_nal::SPS => 2 + 1 + 11,
            _ => continue,
        };
        let mut plain = remove_emulation_prevention(set);
        if let Some(level) = plain.get_mut(at).filter(|level| **level < least) {
            *level = least;
            *set = add_emulation_prevention(&plain);
        }
    }
}

/// `plain` with a 3 wherever two zero bytes come before a byte of 3 or
/// less, or the end.
fn add_emulation_prevention(plain: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(plain.len() + 8);
    let mut zeros = 0;
    for &byte in plain {
        if zeros >= 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        out.push(byte);
        zeros = if byte == 0 { zeros + 1 } else { 0 };
    }
    if zeros > 0 {
        out.push(3);
    }
    out
}

/// `sets` behind start codes, in order.
#[must_use]
pub fn annex_b(sets: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(sets.iter().map(|set| set.len() + 4).sum());
    for set in sets {
        out.extend_from_slice(&START_CODE);
        out.extend_from_slice(set);
    }
    out
}

/// The `avcC` or `hvcC` record of Annex B parameter sets.
///
/// # Errors
///
/// Why the parameter sets give no record.
pub fn record(codec: VideoCodec, parameter_sets: &[u8]) -> Result<Vec<u8>, BitstreamError> {
    match codec {
        VideoCodec::Hevc => hevc_decoder_configuration(parameter_sets),
        _ => avc_decoder_configuration(parameter_sets),
    }
}

/// `data`, NAL units after 4-byte lengths, as an Annex B access unit, and
/// whether a decoder can start from it. `parameter_sets` (Annex B) go in
/// front of such a picture; any the encoder left inside are dropped, so
/// each is there once.
///
/// # Errors
///
/// When a length does not fit `data`.
pub fn access_unit(
    codec: VideoCodec,
    data: &[u8],
    parameter_sets: &[u8],
) -> Result<(Vec<u8>, bool), BitstreamError> {
    let units = split_length_prefixed(data)?;
    let keyframe = units.iter().any(|unit| is_random_access(codec, unit));
    let mut out = Vec::with_capacity(data.len() + if keyframe { parameter_sets.len() } else { 0 });
    if keyframe {
        out.extend_from_slice(parameter_sets);
    }
    for unit in units {
        if !is_parameter_set(codec, unit) {
            out.extend_from_slice(&START_CODE);
            out.extend_from_slice(unit);
        }
    }
    Ok((out, keyframe))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefixed(units: &[&[u8]]) -> Vec<u8> {
        units
            .iter()
            .flat_map(|unit| {
                let mut out = u32::try_from(unit.len()).unwrap().to_be_bytes().to_vec();
                out.extend_from_slice(unit);
                out
            })
            .collect()
    }

    #[test]
    fn a_keyframe_gets_its_parameter_sets_once() {
        let sets = annex_b(&[vec![0x67, 1], vec![0x68, 2]]);
        assert_eq!(sets, [0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 2]);
        // An SEI, the parameter sets again, then the IDR slice.
        let data = prefixed(&[&[0x06, 9], &[0x67, 1], &[0x68, 2], &[0x65, 7]]);
        let (unit, keyframe) = access_unit(VideoCodec::H264, &data, &sets).unwrap();
        assert!(keyframe);
        let mut expected = sets.clone();
        expected.extend_from_slice(&[0, 0, 0, 1, 0x06, 9, 0, 0, 0, 1, 0x65, 7]);
        assert_eq!(unit, expected);

        let (unit, keyframe) =
            access_unit(VideoCodec::H264, &prefixed(&[&[0x41, 5]]), &sets).unwrap();
        assert!(!keyframe);
        assert_eq!(unit, [0, 0, 0, 1, 0x41, 5]);
    }

    #[test]
    fn hevc_pictures_a_decoder_starts_from_are_keyframes() {
        let sets = annex_b(&[vec![0x40, 1], vec![0x42, 1], vec![0x44, 1]]);
        // IDR_W_RADL (19), IDR_N_LP (20), CRA (21), then TRAIL_R (1).
        for (kind, starts) in [(19_u8, true), (20, true), (21, true), (1, false)] {
            let data = prefixed(&[&[kind << 1, 1, 3]]);
            let (unit, keyframe) = access_unit(VideoCodec::Hevc, &data, &sets).unwrap();
            assert_eq!(keyframe, starts, "type {kind}");
            assert_eq!(unit.starts_with(&sets), starts, "type {kind}");
        }
    }

    /// What a Mac wrote at 1280 x 720, 30 frames a second and 2500 kbit/s.
    #[test]
    fn the_level_of_hevc_parameter_sets_is_raised() {
        let vps = [
            0x40, 1, 0x0c, 1, 0xff, 0xff, 1, 0x60, 0, 0, 3, 0, 0xb0, 0, 0, 3, 0, 0, 3, 0, 0x5d,
            0x17, 2, 0x40,
        ];
        let sps = [
            0x42, 1, 1, 1, 0x60, 0, 0, 3, 0, 0xb0, 0, 0, 3, 0, 0, 3, 0, 0x5d, 0xa0, 2, 0x80,
        ];
        let pps = [0x44, 1, 0xc0, 0x72, 0xf0, 0x53, 0x24];
        let before = [vps.to_vec(), sps.to_vec(), pps.to_vec()];
        let mut sets = before.clone();
        raise_hevc_level(&mut sets, 93);
        assert_eq!(sets, before, "level 3.1 is enough");
        raise_hevc_level(&mut sets, 123);
        let mut raised = before.clone();
        raised[0][20] = 123;
        raised[1][17] = 123;
        assert_eq!(sets, raised);
        raise_hevc_level(&mut sets, 93);
        assert_eq!(sets, raised, "never lowered");
        let mut short = [vec![0x42, 1, 1]];
        raise_hevc_level(&mut short, 123);
        assert_eq!(short, [vec![0x42, 1, 1]]);
        assert_eq!(add_emulation_prevention(&[0, 0, 0, 0]), [0, 0, 3, 0, 0, 3]);
    }

    #[test]
    fn a_length_past_the_end_is_refused() {
        assert!(access_unit(VideoCodec::H264, &[0, 0, 0, 9, 0x65], &[]).is_err());
    }
}
