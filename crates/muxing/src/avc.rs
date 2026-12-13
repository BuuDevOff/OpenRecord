//! H.264 in ISO BMFF: the `AVCDecoderConfigurationRecord` (`avcC`) of an
//! `avc1` sample entry, and its samples (ISO/IEC 14496-15).

use bytes::Bytes;
use openrecord_application::ports::encoding::PacketFraming;

use crate::annexb::{self, read_parameter_set, NalRole};

const NAL_SPS: u8 = 7;
const NAL_PPS: u8 = 8;
const NAL_AUD: u8 = 9;
const NAL_FILLER: u8 = 12;

/// A checked `avcC` record and its parameter sets.
#[derive(Debug, Clone)]
pub(crate) struct AvcConfig {
    /// The record as the encoder made it, stored unchanged.
    pub record: Bytes,
    /// Its SPS and PPS NAL units.
    parameter_sets: Vec<Vec<u8>>,
}

/// Parse and check an `avcC` record. Samples are written with 4-byte
/// lengths, so the record must say so (`lengthSizeMinusOne = 3`).
pub(crate) fn parse(record: &Bytes) -> Result<AvcConfig, &'static str> {
    if record.len() < 7 || record[0] != 1 {
        return Err("avcC record must be version 1 with at least 7 bytes");
    }
    if record[4] & 0x03 != 3 {
        return Err("avcC record must use 4-byte NAL unit lengths");
    }
    let mut parameter_sets = Vec::new();
    let mut at = 6;
    let sps_count = record[5] & 0x1F;
    if sps_count == 0 {
        return Err("avcC record holds no SPS");
    }
    for _ in 0..sps_count {
        let unit = read_parameter_set(record, &mut at)?;
        if unit[0] & 0x1F != NAL_SPS {
            return Err("avcC SPS array holds another NAL unit type");
        }
        parameter_sets.push(unit.to_vec());
    }
    let pps_count = *record.get(at).ok_or("avcC record is truncated")?;
    at += 1;
    if pps_count == 0 {
        return Err("avcC record holds no PPS");
    }
    for _ in 0..pps_count {
        let unit = read_parameter_set(record, &mut at)?;
        if unit[0] & 0x1F != NAL_PPS {
            return Err("avcC PPS array holds another NAL unit type");
        }
        parameter_sets.push(unit.to_vec());
    }
    Ok(AvcConfig {
        record: record.clone(),
        parameter_sets,
    })
}

fn role(unit: &[u8]) -> NalRole {
    match unit[0] & 0x1F {
        NAL_AUD | NAL_FILLER => NalRole::Drop,
        NAL_SPS | NAL_PPS => NalRole::ParameterSet,
        _ => NalRole::Keep,
    }
}

/// The MP4 sample of an H.264 access unit framed as `framing`.
pub(crate) fn sample(
    config: &AvcConfig,
    packet: &Bytes,
    framing: PacketFraming,
) -> Result<Bytes, String> {
    annexb::sample(packet, framing, role, &config.parameter_sets)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const SPS: [u8; 4] = [0x67, 0x64, 0x00, 0x1F];
    pub(crate) const PPS: [u8; 3] = [0x68, 0xEE, 0x3C];

    /// An `avcC` record of High profile level 3.1 with [`SPS`] and [`PPS`].
    pub(crate) fn record() -> Bytes {
        let mut out = vec![1, 0x64, 0x00, 0x1F, 0xFF, 0xE1, 0, 4];
        out.extend_from_slice(&SPS);
        out.extend_from_slice(&[1, 0, 3]);
        out.extend_from_slice(&PPS);
        out.extend_from_slice(&[0xFD, 0xF8, 0xF8, 0]);
        Bytes::from(out)
    }

    #[test]
    fn records_are_checked_and_their_parameter_sets_kept() {
        let config = parse(&record()).unwrap();
        assert_eq!(config.parameter_sets, vec![SPS.to_vec(), PPS.to_vec()]);
        assert_eq!(config.record, record());

        let mut two_byte_lengths = record().to_vec();
        two_byte_lengths[4] = 0xFD;
        assert!(parse(&Bytes::from(two_byte_lengths)).is_err());
        let mut no_sps = record().to_vec();
        no_sps[5] = 0xE0;
        assert!(parse(&Bytes::from(no_sps)).is_err());
        let mut swapped = record().to_vec();
        swapped[8] = 0x68;
        assert!(parse(&Bytes::from(swapped)).is_err());
        assert!(parse(&record().slice(..10)).is_err());
        assert!(parse(&Bytes::from_static(&[0x81, 0, 0x0C, 0])).is_err());
    }

    #[test]
    fn samples_drop_delimiters_filler_and_matching_parameter_sets() {
        let config = parse(&record()).unwrap();
        let mut packet = vec![0, 0, 0, 1, 0x09, 0x10];
        let mut length_prefixed = vec![0, 0, 0, 2, 0x09, 0x10];
        for unit in [
            &SPS[..],
            &PPS[..],
            &[0x65, 0x88, 0x84][..],
            &[0x0C, 0xFF, 0x80][..],
        ] {
            packet.extend_from_slice(&[0, 0, 1]);
            packet.extend_from_slice(unit);
            length_prefixed.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
            length_prefixed.extend_from_slice(unit);
        }
        let stored = sample(&config, &Bytes::from(packet), PacketFraming::AnnexB).unwrap();
        assert_eq!(stored.as_ref(), &[0, 0, 0, 3, 0x65, 0x88, 0x84]);
        let lp = sample(
            &config,
            &Bytes::from(length_prefixed),
            PacketFraming::LengthPrefixed4,
        );
        assert_eq!(lp.unwrap(), stored);

        let changed = [0, 0, 1, 0x67, 0x4D, 0x00, 0x1F, 0, 0, 1, 0x65, 0x88];
        assert!(sample(
            &config,
            &Bytes::copy_from_slice(&changed),
            PacketFraming::AnnexB
        )
        .is_err());
    }
}
