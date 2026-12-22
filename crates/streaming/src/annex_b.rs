//! H.264 and HEVC access units behind Annex B start codes, as MPEG
//! transport streams and WebRTC packetizers take them (ADR-0312).
//!
//! Encoders hand out either framing (`EncodedPacket::framing`), with or
//! without the parameter sets in front of a keyframe. A receiver that
//! joins at a keyframe needs them in the stream, so they are taken from
//! the decoder configuration record when the packet has none.

use std::ops::Range;

use openrecord_application::ports::encoding::PacketFraming;

use crate::nal::{self, NalCodec, NalError};

/// The start code written in front of every unit.
const START_CODE: [u8; 4] = [0, 0, 0, 1];

/// The access unit delimiter of `codec`, "any slice type" allowed.
/// ISO/IEC 13818-1 asks for one at the start of every access unit of a
/// transport stream (2.14.1 for H.264, 2.17.1 for HEVC).
const fn delimiter(codec: NalCodec) -> &'static [u8] {
    match codec {
        NalCodec::H264 => &[0, 0, 0, 1, 0x09, 0xF0],
        NalCodec::Hevc => &[0, 0, 0, 1, 0x46, 0x01, 0x50],
    }
}

/// Whether `unit` is a parameter set (SPS and PPS; VPS too for HEVC).
fn is_parameter_set(codec: NalCodec, unit: &[u8]) -> bool {
    match (codec, unit.first()) {
        (NalCodec::H264, Some(&header)) => matches!(header & 0x1F, 7 | 8),
        (NalCodec::Hevc, Some(&header)) => matches!((header >> 1) & 0x3F, 32..=34),
        (_, None) => false,
    }
}

/// Rewrites the packets of one video track as Annex B access units.
#[derive(Debug, Clone)]
pub(crate) struct AnnexB {
    codec: NalCodec,
    /// The parameter sets of the configuration record, behind start codes.
    parameter_sets: Vec<u8>,
    /// Whether every access unit starts with a delimiter.
    delimited: bool,
    lengths: Vec<u8>,
    runs: Vec<Range<usize>>,
}

impl AnnexB {
    /// For `codec`, with the parameter sets of its configuration record
    /// `config` (`avcC` or `hvcC`).
    pub(crate) fn new(codec: NalCodec, config: &[u8], delimited: bool) -> Result<Self, NalError> {
        Ok(Self {
            codec,
            parameter_sets: parameter_sets(codec, config)?,
            delimited,
            lengths: Vec::new(),
            runs: Vec::new(),
        })
    }

    /// Append the access unit `data` to `out`.
    pub(crate) fn write(
        &mut self,
        framing: PacketFraming,
        data: &[u8],
        keyframe: bool,
        out: &mut Vec<u8>,
    ) -> Result<(), NalError> {
        // Either way: units behind 4-byte lengths, without delimiters.
        self.lengths.clear();
        self.runs.clear();
        let source: &[u8] = match framing {
            PacketFraming::AnnexB => {
                nal::annex_b_to_length_prefixed(self.codec, data, &mut self.lengths)?;
                self.runs.push(0..self.lengths.len());
                &self.lengths
            }
            PacketFraming::LengthPrefixed4 => {
                nal::length_prefixed_runs(self.codec, data, &mut self.runs)?;
                data
            }
            PacketFraming::Raw | PacketFraming::Obu => return Err(NalError::NotAnnexB),
        };
        let units = || self.runs.iter().flat_map(|run| Units(&source[run.clone()]));
        if self.delimited {
            out.extend_from_slice(delimiter(self.codec));
        }
        if keyframe && !units().any(|unit| is_parameter_set(self.codec, unit)) {
            out.extend_from_slice(&self.parameter_sets);
        }
        for unit in units() {
            out.extend_from_slice(&START_CODE);
            out.extend_from_slice(unit);
        }
        Ok(())
    }
}

/// The units of checked data where each is behind its 4-byte length.
struct Units<'a>(&'a [u8]);

impl<'a> Iterator for Units<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let (length, rest) = self.0.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        let (unit, rest) = rest.split_at_checked(length)?;
        self.0 = rest;
        Some(unit)
    }
}

/// Reads a configuration record from its start.
struct Record<'a>(&'a [u8]);

impl<'a> Record<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], NalError> {
        let (taken, rest) = self
            .0
            .split_at_checked(len)
            .ok_or(NalError::InvalidConfig)?;
        self.0 = rest;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, NalError> {
        Ok(self.take(1)?[0])
    }

    fn short(&mut self) -> Result<usize, NalError> {
        let bytes = self.take(2)?;
        Ok(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
    }

    /// `count` units, each behind a 2-byte length, onto `out`.
    fn units(&mut self, count: usize, out: &mut Vec<u8>) -> Result<(), NalError> {
        for _ in 0..count {
            let length = self.short()?;
            let unit = self.take(length)?;
            out.extend_from_slice(&START_CODE);
            out.extend_from_slice(unit);
        }
        Ok(())
    }
}

/// The parameter sets of a configuration record (ISO/IEC 14496-15,
/// 5.3.3.1 and 8.3.3.1), behind start codes, in its order.
fn parameter_sets(codec: NalCodec, config: &[u8]) -> Result<Vec<u8>, NalError> {
    nal::check_config(codec, config)?;
    let mut out = Vec::new();
    let mut record = Record(config);
    match codec {
        NalCodec::H264 => {
            record.take(5)?;
            let sps = record.byte()? & 0x1F;
            record.units(usize::from(sps), &mut out)?;
            // A record cut after its fixed part lists no picture sets.
            if !record.0.is_empty() {
                let pps = record.byte()?;
                record.units(usize::from(pps), &mut out)?;
            }
        }
        NalCodec::Hevc => {
            record.take(22)?;
            for _ in 0..record.byte()? {
                record.byte()?;
                let count = record.short()?;
                record.units(count, &mut out)?;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One SPS `67 42 C0 1E` and one PPS `68 CE`.
    const AVCC: [u8; 17] = [
        1, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0, 4, 0x67, 0x42, 0xC0, 0x1E, 1, 0, 2, 0x68, 0xCE,
    ];

    fn hvcc() -> Vec<u8> {
        let mut record = vec![0; 22];
        record[0] = 1;
        record.push(3);
        for (kind, unit) in [(32, [0x40, 1]), (33, [0x42, 1]), (34, [0x44, 1])] {
            record.extend_from_slice(&[0x80 | kind, 0, 1, 0, 2]);
            record.extend_from_slice(&unit);
        }
        record
    }

    fn write(annex_b: &mut AnnexB, framing: PacketFraming, data: &[u8], key: bool) -> Vec<u8> {
        let mut out = Vec::new();
        annex_b.write(framing, data, key, &mut out).unwrap();
        out
    }

    #[test]
    fn a_keyframe_without_parameter_sets_gets_those_of_the_record() {
        let mut annex_b = AnnexB::new(NalCodec::H264, &AVCC, true).unwrap();
        let expected = [
            0, 0, 0, 1, 0x09, 0xF0, // delimiter
            0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1E, // SPS
            0, 0, 0, 1, 0x68, 0xCE, // PPS
            0, 0, 0, 1, 0x65, 0x88, // IDR slice
        ];
        let prefixed = [0, 0, 0, 2, 0x65, 0x88];
        let started = [0, 0, 1, 0x65, 0x88];
        assert_eq!(
            write(
                &mut annex_b,
                PacketFraming::LengthPrefixed4,
                &prefixed,
                true
            ),
            expected
        );
        assert_eq!(
            write(&mut annex_b, PacketFraming::AnnexB, &started, true),
            expected
        );
    }

    #[test]
    fn parameter_sets_in_the_packet_are_not_repeated() {
        let mut annex_b = AnnexB::new(NalCodec::H264, &AVCC, false).unwrap();
        let own = [
            0, 0, 0, 2, 0x09, 0x10, // the encoder's own delimiter: dropped
            0, 0, 0, 2, 0x67, 0x64, //
            0, 0, 0, 2, 0x68, 0xEE, //
            0, 0, 0, 2, 0x65, 0x88,
        ];
        assert_eq!(
            write(&mut annex_b, PacketFraming::LengthPrefixed4, &own, true),
            [0, 0, 0, 1, 0x67, 0x64, 0, 0, 0, 1, 0x68, 0xEE, 0, 0, 0, 1, 0x65, 0x88]
        );
        // Another picture gets neither.
        let other = [0, 0, 0, 1, 0x41];
        assert_eq!(
            write(&mut annex_b, PacketFraming::LengthPrefixed4, &other, false),
            other
        );
    }

    #[test]
    fn hevc_takes_the_three_parameter_sets() {
        let mut annex_b = AnnexB::new(NalCodec::Hevc, &hvcc(), true).unwrap();
        let slice = [0, 0, 0, 2, 0x26, 1];
        assert_eq!(
            write(&mut annex_b, PacketFraming::LengthPrefixed4, &slice, true),
            [
                0, 0, 0, 1, 0x46, 0x01, 0x50, //
                0, 0, 0, 1, 0x40, 1, //
                0, 0, 0, 1, 0x42, 1, //
                0, 0, 0, 1, 0x44, 1, //
                0, 0, 0, 1, 0x26, 1
            ]
        );
    }

    #[test]
    fn broken_records_and_packets_are_refused() {
        // Whole up to the end of the sequence sets, or whole.
        let whole = [12, AVCC.len()];
        for len in 0..=AVCC.len() {
            assert_eq!(
                AnnexB::new(NalCodec::H264, &AVCC[..len], true).is_ok(),
                whole.contains(&len),
                "{len} bytes of a record"
            );
        }
        let hvcc = hvcc();
        for len in 0..hvcc.len() {
            assert!(AnnexB::new(NalCodec::Hevc, &hvcc[..len], true).is_err());
        }
        let mut annex_b = AnnexB::new(NalCodec::H264, &AVCC, true).unwrap();
        let mut out = Vec::new();
        for (framing, data) in [
            (PacketFraming::AnnexB, [0, 0, 0, 2, 0x65, 0x88]),
            (PacketFraming::LengthPrefixed4, [0, 0, 0, 9, 0x65, 0x88]),
            (PacketFraming::Raw, [0, 0, 0, 2, 0x65, 0x88]),
            (PacketFraming::Obu, [0, 0, 0, 2, 0x65, 0x88]),
        ] {
            assert!(annex_b.write(framing, &data, true, &mut out).is_err());
        }
    }
}
