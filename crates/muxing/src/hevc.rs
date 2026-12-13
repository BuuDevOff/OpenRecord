//! HEVC in ISO BMFF: the `HEVCDecoderConfigurationRecord` (`hvcC`) of an
//! `hvc1` sample entry, and its samples (ISO/IEC 14496-15).

use bytes::Bytes;
use openrecord_application::ports::encoding::PacketFraming;

use crate::annexb::{self, read_parameter_set, NalRole};

const NAL_VPS: u8 = 32;
const NAL_SPS: u8 = 33;
const NAL_PPS: u8 = 34;
const NAL_AUD: u8 = 35;
const NAL_FILLER: u8 = 38;

/// Byte of `lengthSizeMinusOne` in the record.
const LENGTH_SIZE_AT: usize = 21;
/// Size of the record before its NAL unit arrays.
const HEADER_LEN: usize = 23;

/// A checked `hvcC` record and its parameter sets.
#[derive(Debug, Clone)]
pub(crate) struct HevcConfig {
    /// The record as the encoder made it, stored unchanged.
    pub record: Bytes,
    /// Its VPS, SPS and PPS NAL units.
    parameter_sets: Vec<Vec<u8>>,
}

fn nal_type(unit: &[u8]) -> u8 {
    (unit[0] >> 1) & 0x3F
}

/// Parse and check an `hvcC` record: version 1, 4-byte NAL unit lengths,
/// and complete VPS, SPS and PPS arrays, as an `hvc1` sample entry
/// requires.
pub(crate) fn parse(record: &Bytes) -> Result<HevcConfig, &'static str> {
    if record.len() < HEADER_LEN || record[0] != 1 {
        return Err("hvcC record must be version 1 with at least 23 bytes");
    }
    if record[LENGTH_SIZE_AT] & 0x03 != 3 {
        return Err("hvcC record must use 4-byte NAL unit lengths");
    }
    let arrays = record[HEADER_LEN - 1];
    let mut at = HEADER_LEN;
    let mut parameter_sets = Vec::new();
    let mut seen = [false; 3];
    for _ in 0..arrays {
        let header = *record.get(at).ok_or("hvcC record is truncated")?;
        let count = record
            .get(at + 1..at + 3)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
            .ok_or("hvcC record is truncated")?;
        at += 3;
        let kind = header & 0x3F;
        let slot = match kind {
            NAL_VPS => Some(0),
            NAL_SPS => Some(1),
            NAL_PPS => Some(2),
            _ => None,
        };
        if let Some(slot) = slot {
            if header & 0x80 == 0 {
                return Err("hvcC parameter-set arrays must be complete for hvc1");
            }
            seen[slot] |= count > 0;
        }
        for _ in 0..count {
            let unit = read_parameter_set(record, &mut at)?;
            if nal_type(unit) != kind {
                return Err("hvcC array holds a NAL unit of another type");
            }
            if slot.is_some() {
                parameter_sets.push(unit.to_vec());
            }
        }
    }
    if seen != [true; 3] {
        return Err("hvcC record needs a VPS, an SPS and a PPS");
    }
    Ok(HevcConfig {
        record: record.clone(),
        parameter_sets,
    })
}

fn role(unit: &[u8]) -> NalRole {
    match nal_type(unit) {
        NAL_AUD | NAL_FILLER => NalRole::Drop,
        NAL_VPS | NAL_SPS | NAL_PPS => NalRole::ParameterSet,
        _ => NalRole::Keep,
    }
}

/// The MP4 sample of an HEVC access unit framed as `framing`.
pub(crate) fn sample(
    config: &HevcConfig,
    packet: &Bytes,
    framing: PacketFraming,
) -> Result<Bytes, String> {
    annexb::sample(packet, framing, role, &config.parameter_sets)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const VPS: [u8; 4] = [0x40, 0x01, 0x0C, 0x01];
    pub(crate) const SPS: [u8; 4] = [0x42, 0x01, 0x01, 0x01];
    pub(crate) const PPS: [u8; 4] = [0x44, 0x01, 0xC1, 0x72];

    /// An `hvcC` record of Main profile level 4.0 with [`VPS`], [`SPS`] and
    /// [`PPS`].
    pub(crate) fn record() -> Bytes {
        let mut out = vec![1, 0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 120];
        out.extend_from_slice(&[0xF0, 0x00, 0xFC, 0xFD, 0xF8, 0xF8, 0, 0, 0x0F, 3]);
        for (kind, unit) in [(NAL_VPS, VPS), (NAL_SPS, SPS), (NAL_PPS, PPS)] {
            out.extend_from_slice(&[0x80 | kind, 0, 1, 0, 4]);
            out.extend_from_slice(&unit);
        }
        Bytes::from(out)
    }

    #[test]
    fn records_are_checked_and_their_parameter_sets_kept() {
        let config = parse(&record()).unwrap();
        assert_eq!(
            config.parameter_sets,
            vec![VPS.to_vec(), SPS.to_vec(), PPS.to_vec()]
        );

        let mut two_byte_lengths = record().to_vec();
        two_byte_lengths[LENGTH_SIZE_AT] = 0x0D;
        assert!(parse(&Bytes::from(two_byte_lengths)).is_err());
        let mut incomplete = record().to_vec();
        incomplete[HEADER_LEN] = NAL_VPS;
        assert!(parse(&Bytes::from(incomplete)).is_err());
        let mut no_pps = record().to_vec();
        no_pps[HEADER_LEN - 1] = 2;
        assert!(parse(&Bytes::from(no_pps)).is_err());
        assert!(parse(&record().slice(..30)).is_err());
    }

    #[test]
    fn samples_drop_delimiters_filler_and_matching_parameter_sets() {
        let config = parse(&record()).unwrap();
        let slice = [0x26, 0x01, 0xAF, 0x05];
        let mut packet = vec![0, 0, 0, 1, 0x46, 0x01, 0x10];
        let mut length_prefixed = vec![0, 0, 0, 3, 0x46, 0x01, 0x10];
        for unit in [
            &VPS[..],
            &SPS[..],
            &PPS[..],
            &slice[..],
            &[0x4C, 0x01, 0xFF][..],
        ] {
            packet.extend_from_slice(&[0, 0, 1]);
            packet.extend_from_slice(unit);
            length_prefixed.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
            length_prefixed.extend_from_slice(unit);
        }
        let stored = sample(&config, &Bytes::from(packet), PacketFraming::AnnexB).unwrap();
        let mut expected = vec![0, 0, 0, 4];
        expected.extend_from_slice(&slice);
        assert_eq!(stored.as_ref(), expected.as_slice());
        let lp = sample(
            &config,
            &Bytes::from(length_prefixed),
            PacketFraming::LengthPrefixed4,
        );
        assert_eq!(lp.unwrap(), stored);

        let changed = [0, 0, 1, 0x42, 0x01, 0x01, 0x02, 0, 0, 1, 0x26, 0x01, 0xAF];
        assert!(sample(
            &config,
            &Bytes::copy_from_slice(&changed),
            PacketFraming::AnnexB
        )
        .is_err());
    }
}
