//! HEVC's slice headers (7.3.6).

use super::h264_slice::{Kind, Weights};
use super::hevc::{Pps, ShortSet, Sps};
use super::Bits;

/// The type of a unit.
pub(crate) fn unit_type(unit: &[u8]) -> u8 {
    openrecord_media_core::bitstream::hevc_nal_type(unit)
}

/// The header of a slice segment.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Slice {
    pub(crate) unit: u8,
    pub(crate) first: bool,
    pub(crate) dependent: bool,
    /// The largest block it starts at.
    pub(crate) address: u32,
    pub(crate) pps: u8,
    pub(crate) kind: Kind,
    /// The picture is shown.
    pub(crate) shown: bool,
    pub(crate) plane: u8,
    pub(crate) lsb: u32,
    pub(crate) short: ShortSet,
    /// The bits the set takes when it is here and not in the sequence.
    pub(crate) set_bits: u32,
    /// Long-term pictures: their low bits, how many cycles back when the
    /// whole count is said, and whether each is used.
    pub(crate) long: Vec<(u32, Option<u32>, bool)>,
    pub(crate) temporal: bool,
    pub(crate) offsets: (bool, bool),
    pub(crate) active: [u8; 2],
    /// The entries of each list, when they are not in order.
    pub(crate) entries: [Option<Vec<u8>>; 2],
    pub(crate) no_second_motion: bool,
    pub(crate) cabac_init: bool,
    /// Where the motion of another picture is from.
    pub(crate) collocated: (bool, u8),
    pub(crate) denominators: (u8, i8),
    /// Less the unit weight; the offsets of chroma as they are used.
    pub(crate) weights: [Weights; 2],
    pub(crate) merge: u8,
    pub(crate) qp: i8,
    pub(crate) chroma_qp: [i8; 2],
    pub(crate) no_deblocking: bool,
    pub(crate) deblocking: (i8, i8),
    pub(crate) across: bool,
    /// Where its blocks start, in bytes without emulation prevention.
    pub(crate) start: usize,
}

/// The set the slice `unit` is of, before the rest of it is known.
pub(crate) fn set_of(unit: &[u8]) -> Option<u8> {
    let mut bits = Bits::of(&unit[..unit.len().min(64)]);
    bits.skip(16)?;
    bits.flag()?;
    if (16..=23).contains(&unit_type(unit)) {
        bits.flag()?;
    }
    bits.small(63)
}

impl Slice {
    /// Read the header of `unit`. A dependent one repeats `last`, the
    /// slice before it.
    pub(crate) fn read(unit: &[u8], sps: &Sps, pps: &Pps, last: Option<&Self>) -> Option<Self> {
        let mut bits = Bits::of(unit);
        bits.skip(16)?;
        let kind = unit_type(unit);
        let first = bits.flag()?;
        if (16..=23).contains(&kind) {
            bits.flag()?;
        }
        let set = bits.small(63)?;
        let dependent = !first && pps.dependent && bits.flag()?;
        let address = if first {
            0
        } else {
            let blocks = sps.blocks();
            let count = (blocks - 1).bit_width();
            bits.bits(count).filter(|&address| address < blocks)?
        };
        let mut slice = if dependent {
            Self {
                first,
                dependent,
                address,
                ..last?.clone()
            }
        } else {
            let mut slice = Self {
                unit: kind,
                first,
                dependent,
                address,
                pps: set,
                kind: Kind::I,
                shown: true,
                plane: 0,
                lsb: 0,
                short: ShortSet::default(),
                set_bits: 0,
                long: Vec::new(),
                temporal: false,
                offsets: (false, false),
                active: [0; 2],
                entries: [None, None],
                no_second_motion: false,
                cabac_init: false,
                collocated: (true, 0),
                denominators: (0, 0),
                weights: [Weights::default(), Weights::default()],
                merge: 5,
                qp: 0,
                chroma_qp: [0; 2],
                no_deblocking: pps.no_deblocking,
                deblocking: pps.deblocking,
                across: pps.across_slices,
                start: 0,
            };
            slice.own(&mut bits, sps, pps)?;
            slice
        };
        if pps.tiles.is_some() || pps.wavefront {
            let count = bits.upto(22 * 440)?;
            if count > 0 {
                let size = bits.upto(31)? as usize + 1;
                // The entry points are found again by the card; a header
                // too long to have been kept whole is not that of a level.
                bits.skip(size * count as usize)?;
            }
        }
        if pps.header_extension {
            let length = bits.upto(256)?;
            bits.skip(length as usize * 8)?;
        }
        // The one, then zeros to the next byte.
        bits.skip(1)?;
        slice.start = bits.position().div_ceil(8);
        Some(slice)
    }

    /// What a dependent slice does not say.
    fn own(&mut self, bits: &mut Bits, sps: &Sps, pps: &Pps) -> Option<()> {
        bits.skip(usize::from(pps.extra_bits))?;
        self.kind = match bits.ue()? {
            0 => Kind::B,
            1 => Kind::P,
            2 => Kind::I,
            _ => return None,
        };
        if pps.output_flag {
            self.shown = bits.flag()?;
        }
        if sps.separate {
            self.plane = bits.byte(2)?;
        }
        if !matches!(self.unit, 19 | 20) {
            self.pictures(bits, sps)?;
        }
        if sps.offsets {
            self.offsets.0 = bits.flag()?;
            self.offsets.1 = sps.chroma != 0 && !sps.separate && bits.flag()?;
        }
        if self.kind != Kind::I {
            self.prediction(bits, sps, pps)?;
        }
        self.qp = bits.signed()?;
        if pps.slice_chroma_qp {
            self.chroma_qp = [bits.signed()?, bits.signed()?];
        }
        if pps.override_deblocking && bits.flag()? {
            self.no_deblocking = bits.flag()?;
            if !self.no_deblocking {
                self.deblocking = (bits.signed()?, bits.signed()?);
            }
        }
        let filtered = self.offsets.0 || self.offsets.1 || !self.no_deblocking;
        if pps.across_slices && filtered {
            self.across = bits.flag()?;
        }
        Some(())
    }

    /// The pictures kept beside this one.
    fn pictures(&mut self, bits: &mut Bits, sps: &Sps) -> Option<()> {
        self.lsb = bits.bits(sps.lsb_bits)?;
        let count = u32::try_from(sps.sets.len()).ok()?;
        if bits.flag()? {
            let width = count.saturating_sub(1).bit_width();
            let index = bits.bits(width)?;
            self.short = sps.sets.get(index as usize)?.clone();
        } else {
            let start = bits.position();
            self.short = ShortSet::read(bits, &sps.sets, true)?;
            self.set_bits = u32::try_from(bits.position() - start).ok()?;
        }
        if let Some(known) = &sps.long {
            let listed = u32::try_from(known.len()).ok()?;
            let from_list = if listed > 0 { bits.upto(listed)? } else { 0 };
            let own = bits.upto(33)?;
            let mut cycles = 0;
            for place in 0..from_list + own {
                let (lsb, used) = if place < from_list {
                    let index = bits.bits((listed - 1).bit_width())?;
                    *known.get(index as usize)?
                } else {
                    (bits.bits(sps.lsb_bits)?, bits.flag()?)
                };
                if place == 0 || place == from_list {
                    cycles = 0;
                }
                let whole = bits.flag()?;
                if whole {
                    cycles = bits.ue()?.checked_add(cycles)?;
                }
                self.long.push((lsb, whole.then_some(cycles), used));
            }
        }
        if sps.temporal {
            self.temporal = bits.flag()?;
        }
        Some(())
    }

    /// How many pictures this one predicts from.
    pub(crate) fn used(&self) -> usize {
        let short = self.short.before.iter().chain(&self.short.after);
        short.filter(|(_, used)| *used).count() + self.long.iter().filter(|long| long.2).count()
    }

    fn prediction(&mut self, bits: &mut Bits, sps: &Sps, pps: &Pps) -> Option<()> {
        let lists = if self.kind == Kind::B { 2 } else { 1 };
        self.active = pps.active;
        if bits.flag()? {
            for active in &mut self.active[..lists] {
                *active = bits.small(14)? + 1;
            }
        }
        if lists == 1 {
            self.active[1] = 0;
        }
        let used = self.used();
        if pps.list_changes && used > 1 {
            let width = u32::try_from(used - 1).ok()?.bit_width();
            for list in 0..lists {
                if bits.flag()? {
                    let read = |_| bits.byte(width);
                    let entries = (0..self.active[list]).map(read);
                    self.entries[list] = Some(entries.collect::<Option<_>>()?);
                }
            }
        }
        if self.kind == Kind::B {
            self.no_second_motion = bits.flag()?;
        }
        if pps.cabac_init {
            self.cabac_init = bits.flag()?;
        }
        if self.temporal {
            if self.kind == Kind::B {
                self.collocated.0 = bits.flag()?;
            }
            let from = usize::from(!self.collocated.0);
            if self.active[from] > 1 {
                self.collocated.1 = bits.small(self.active[from] - 1)?;
            }
        }
        if (self.kind == Kind::P && pps.weighted) || (self.kind == Kind::B && pps.biweighted) {
            self.weights(bits, lists, sps.chroma != 0 && !sps.separate)?;
        }
        self.merge = bits.small(4)?;
        Some(())
    }

    /// `pred_weight_table()` (7.3.6.3), of pictures that are never this one.
    fn weights(&mut self, bits: &mut Bits, lists: usize, chroma: bool) -> Option<()> {
        self.denominators.0 = bits.small(7)?;
        if chroma {
            self.denominators.1 = bits.signed()?;
        }
        let shift = i32::from(self.denominators.0) + i32::from(self.denominators.1);
        if !(0..=7).contains(&shift) {
            return None;
        }
        for list in 0..lists {
            let weights = &mut self.weights[list];
            let count = usize::from(self.active[list]);
            let luma = (0..count)
                .map(|_| bits.flag())
                .collect::<Option<Vec<_>>>()?;
            let tinted = (0..count)
                .map(|_| Some(chroma && bits.flag()?))
                .collect::<Option<Vec<_>>>()?;
            weights.any_luma = luma.contains(&true);
            weights.any_chroma = tinted.contains(&true);
            for (luma, tinted) in luma.into_iter().zip(tinted) {
                weights.luma.push(if luma {
                    (bits.signed()?.into(), bits.signed()?.into())
                } else {
                    (0, 0)
                });
                let mut both = [(0, 0); 2];
                for weight in both.iter_mut().filter(|_| tinted) {
                    let delta = i32::from(bits.signed()?);
                    let offset = bits.se()?;
                    let unit = (1 << shift) + delta;
                    let used = 128_i64 + i64::from(offset) - ((128 * i64::from(unit)) >> shift);
                    let used = i16::try_from(used.clamp(-128, 127)).ok()?;
                    *weight = (i16::try_from(delta).ok()?, used);
                }
                weights.chroma.push(both);
            }
        }
        Some(())
    }
}
