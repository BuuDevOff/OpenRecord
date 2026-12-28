//! H.264 and HEVC streams: the units they are made of and what their
//! headers say (ITU-T H.264 and H.265), for the decoders of the system.
//!
//! macOS needs the first headers alone; on Linux VA-API decodes the pixels
//! and is told everything else, down to each slice.

pub(crate) mod h264;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod h264_refs;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod h264_slice;
pub(crate) mod hevc;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod hevc_refs;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod hevc_slice;
pub(crate) mod vui;

use openrecord_media_core::bitstream::{remove_emulation_prevention, split_annex_b};

use super::bits::Bytes;
use super::media::Layout;
#[cfg(target_os = "linux")]
use super::media::{Codec, Track};
use super::video::Fault;

/// Bytes of a slice its header fits in.
const HEADER: usize = 4_096;

/// The NAL units of a packet. What cannot be split any more is left out.
pub(crate) fn units(data: &[u8], layout: Layout) -> Result<Vec<&[u8]>, Fault> {
    let Layout::Lengths(bytes) = layout else {
        return split_annex_b(data).map_err(|_| "a packet without a start code");
    };
    let mut rest = Bytes(data);
    let mut units = Vec::new();
    while !rest.0.is_empty() {
        let length = rest
            .take(usize::from(bytes))
            .ok_or("a packet cut short")?
            .iter()
            .fold(0_usize, |length, &byte| length << 8 | usize::from(byte));
        let unit = rest.take(length).ok_or("a packet cut short")?;
        if !unit.is_empty() {
            units.push(unit);
        }
    }
    Ok(units)
}

/// The parameter sets of an `avcC` record.
pub(crate) fn of_avcc(record: &[u8]) -> Option<Vec<&[u8]>> {
    let mut record = Bytes(record);
    record.take(5)?;
    let mut sets = Vec::new();
    for mask in [0x1F, 0xFF] {
        for _ in 0..record.u8()? & mask {
            let length = record.u16()?;
            sets.push(record.take(usize::from(length))?);
        }
    }
    Some(sets)
}

/// The parameter sets of an `hvcC` record.
pub(crate) fn of_hvcc(record: &[u8]) -> Option<Vec<&[u8]>> {
    let mut record = Bytes(record);
    record.take(22)?;
    let mut sets = Vec::new();
    for _ in 0..record.u8()? {
        record.u8()?;
        for _ in 0..record.u16()? {
            let length = record.u16()?;
            sets.push(record.take(usize::from(length))?);
        }
    }
    Some(sets)
}

/// The settings a container gives with `track`, one unit each.
#[cfg(target_os = "linux")]
pub(crate) fn settings(track: &Track) -> Vec<Vec<u8>> {
    // A stream with start codes may have its settings so too.
    let units = if track.setup.starts_with(&[0, 0]) {
        units(&track.setup, Layout::StartCodes).ok()
    } else if track.codec == Codec::H264 {
        of_avcc(&track.setup)
    } else {
        of_hvcc(&track.setup)
    };
    let units = units.unwrap_or_default().into_iter();
    units
        .filter(|unit| !unit.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

/// Reads the bits of a unit. Past its end they are `None`.
#[derive(Debug, Clone)]
pub(crate) struct Bits {
    data: Vec<u8>,
    at: usize,
}

impl Bits {
    /// The bits of `unit` from its first byte, its header included, or of
    /// as much of it as headers fit in.
    pub(crate) fn of(unit: &[u8]) -> Self {
        Self {
            data: remove_emulation_prevention(&unit[..unit.len().min(HEADER)]),
            at: 0,
        }
    }

    /// How many bits were read.
    pub(crate) const fn position(&self) -> usize {
        self.at
    }

    pub(crate) fn skip(&mut self, count: usize) -> Option<()> {
        self.at = self.at.checked_add(count)?;
        (self.at <= self.data.len() * 8).then_some(())
    }

    pub(crate) fn flag(&mut self) -> Option<bool> {
        let byte = self.data.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit == 1)
    }

    /// `u(count)`, at most 32 bits.
    pub(crate) fn bits(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            value = value << 1 | u32::from(self.flag()?);
        }
        Some(value)
    }

    /// `u(count)`, at most 8 bits.
    pub(crate) fn byte(&mut self, count: u32) -> Option<u8> {
        u8::try_from(self.bits(count)?).ok()
    }

    /// `ue(v)`.
    pub(crate) fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }

    /// `ue(v)` of at most `most`.
    pub(crate) fn upto(&mut self, most: u32) -> Option<u32> {
        self.ue().filter(|&value| value <= most)
    }

    /// `ue(v)` of at most `most`, in a byte.
    pub(crate) fn small(&mut self, most: u8) -> Option<u8> {
        u8::try_from(self.upto(u32::from(most))?).ok()
    }

    /// `se(v)`.
    pub(crate) fn se(&mut self) -> Option<i32> {
        let code = i64::from(self.ue()?);
        let value = if code % 2 == 1 {
            (code + 1) / 2
        } else {
            -(code / 2)
        };
        i32::try_from(value).ok()
    }

    /// `se(v)` in a byte.
    pub(crate) fn signed(&mut self) -> Option<i8> {
        i8::try_from(self.se()?).ok()
    }

    /// `more_rbsp_data()`.
    pub(crate) fn more(&self) -> bool {
        let Some(last) = self.data.iter().rposition(|&byte| byte != 0) else {
            return false;
        };
        let end = last * 8 + 7 - self.data[last].trailing_zeros() as usize;
        self.at < end
    }
}

#[cfg(test)]
mod tests;
