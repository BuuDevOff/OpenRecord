//! H.264's slice headers (7.3.3), of whole frames.

use super::h264::{OrderCount, Pps, Sps};
use super::Bits;

/// What a slice predicts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    P,
    B,
    I,
}

/// One weight and one offset.
pub(crate) type Weight = (i16, i16);

/// The weights of one list: luma, Cb and Cr of each reference.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Weights {
    pub(crate) luma: Vec<Weight>,
    pub(crate) chroma: Vec<[Weight; 2]>,
    /// One of them is not the default.
    pub(crate) any_luma: bool,
    pub(crate) any_chroma: bool,
}

/// What becomes of a reference (8.2.5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    DropShort(u32),
    DropLong(u32),
    MakeLong(u32, u32),
    MostLong(u32),
    DropAll,
    CurrentLong(u32),
}

/// How the picture is kept after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Marking {
    /// An IDR picture, kept as a long-term one or not.
    Idr {
        long: bool,
    },
    Sliding,
    Marks(Vec<Mark>),
}

/// The header of a slice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Slice {
    pub(crate) idr: bool,
    pub(crate) reference: bool,
    pub(crate) first: u16,
    pub(crate) kind: Kind,
    pub(crate) pps: u8,
    pub(crate) frame_num: u32,
    pub(crate) lsb: u32,
    pub(crate) delta_bottom: i32,
    pub(crate) deltas: [i32; 2],
    /// A copy of a slice sent twice.
    pub(crate) redundant: bool,
    pub(crate) spatial: bool,
    pub(crate) active: [u8; 2],
    /// Of each list: the operation and its number.
    pub(crate) changes: [Vec<(u32, u32)>; 2],
    pub(crate) denominators: (u8, u8),
    pub(crate) weights: [Weights; 2],
    pub(crate) marking: Marking,
    pub(crate) cabac_init: u8,
    pub(crate) qp_delta: i8,
    /// Which deblocking, and its two offsets.
    pub(crate) deblocking: (u8, i8, i8),
    /// Where its macroblocks start, in bits without emulation prevention.
    pub(crate) start: usize,
}

/// The set the slice `unit` is of, before the rest of it is known.
pub(crate) fn set_of(unit: &[u8]) -> Option<u8> {
    let mut bits = Bits::of(&unit[..unit.len().min(64)]);
    bits.skip(8)?;
    bits.ue()?;
    bits.ue()?;
    bits.small(255)
}

impl Slice {
    /// Read the header of `unit`. An error says what no decoder here has.
    pub(crate) fn read(unit: &[u8], sps: &Sps, pps: &Pps) -> Result<Self, &'static str> {
        const DAMAGED: &str = "a damaged slice";
        let mut bits = Bits::of(unit);
        let fields = |bits: &mut Bits| {
            // Everything before it.
            bits.skip(8)?;
            let head = (bits.upto(65_535)?, bits.upto(9)? % 5, bits.small(255)?);
            let number = bits.bits(sps.frame_num_bits)?;
            Some((head, number, !sps.frames_only && bits.flag()?))
        };
        let ((first, kind, set), number, field) = fields(&mut bits).ok_or(DAMAGED)?;
        if field {
            return Err("an interlaced picture");
        }
        let kind = match kind {
            0 => Kind::P,
            1 => Kind::B,
            2 => Kind::I,
            _ => return Err("a switching slice"),
        };
        let head = unit.first().copied().unwrap_or(0);
        Self::rest(&mut bits, head, (first, kind, set, number), sps, pps).ok_or(DAMAGED)
    }

    fn rest(
        bits: &mut Bits,
        head: u8,
        (first, kind, set, frame_num): (u32, Kind, u8, u32),
        sps: &Sps,
        pps: &Pps,
    ) -> Option<Self> {
        let idr = head & 0x1F == 5;
        let reference = head & 0x60 != 0;
        let mut slice = Self {
            idr,
            reference,
            first: u16::try_from(first).ok()?,
            kind,
            pps: set,
            frame_num,
            lsb: 0,
            delta_bottom: 0,
            deltas: [0; 2],
            redundant: false,
            spatial: false,
            active: pps.active,
            changes: [Vec::new(), Vec::new()],
            denominators: (0, 0),
            weights: [Weights::default(), Weights::default()],
            marking: Marking::Sliding,
            cabac_init: 0,
            qp_delta: 0,
            deblocking: (0, 0, 0),
            start: 0,
        };
        if idr {
            bits.ue()?;
        }
        match &sps.count {
            OrderCount::Lsb(count) => {
                slice.lsb = bits.bits(*count)?;
                if pps.bottom_counts {
                    slice.delta_bottom = bits.se()?;
                }
            }
            OrderCount::Cycle {
                always_zero: false, ..
            } => {
                slice.deltas[0] = bits.se()?;
                if pps.bottom_counts {
                    slice.deltas[1] = bits.se()?;
                }
            }
            _ => {}
        }
        if pps.redundant {
            slice.redundant = bits.ue()? > 0;
        }
        if kind == Kind::B {
            slice.spatial = bits.flag()?;
        }
        if kind != Kind::I && bits.flag()? {
            slice.active[0] = bits.small(31)? + 1;
            if kind == Kind::B {
                slice.active[1] = bits.small(31)? + 1;
            }
        }
        let lists = match kind {
            Kind::I => 0,
            Kind::P => 1,
            Kind::B => 2,
        };
        slice.active[lists..].fill(0);
        for changes in &mut slice.changes[..lists] {
            if !bits.flag()? {
                continue;
            }
            loop {
                let operation = bits.upto(3)?;
                if operation == 3 {
                    break;
                }
                changes.push((operation, bits.ue()?));
                if changes.len() > 66 {
                    return None;
                }
            }
        }
        if (kind == Kind::P && pps.weighted) || (kind == Kind::B && pps.bipred == 1) {
            slice.weights(bits, lists, sps.chroma != 0)?;
        }
        if reference {
            slice.marking = marking(bits, idr)?;
        }
        if pps.cabac && kind != Kind::I {
            slice.cabac_init = bits.small(2)?;
        }
        slice.qp_delta = bits.signed()?;
        if pps.deblocking {
            slice.deblocking.0 = bits.small(2)?;
            if slice.deblocking.0 != 1 {
                slice.deblocking.1 = bits.signed()?;
                slice.deblocking.2 = bits.signed()?;
            }
        }
        slice.start = bits.position();
        Some(slice)
    }

    fn weights(&mut self, bits: &mut Bits, lists: usize, chroma: bool) -> Option<()> {
        self.denominators.0 = bits.small(7)?;
        if chroma {
            self.denominators.1 = bits.small(7)?;
        }
        let flat = |denominator: u8| (1_i16 << denominator, 0_i16);
        let (luma, colour) = (flat(self.denominators.0), flat(self.denominators.1));
        let weight = |bits: &mut Bits| {
            let weight = i16::try_from(bits.se()?).ok()?;
            Some((weight, i16::try_from(bits.se()?).ok()?))
        };
        for list in 0..lists {
            let weights = &mut self.weights[list];
            for _ in 0..self.active[list] {
                let own = bits.flag()?;
                weights.any_luma |= own;
                weights.luma.push(if own { weight(bits)? } else { luma });
                let own = chroma && bits.flag()?;
                weights.any_chroma |= own;
                weights.chroma.push(if own {
                    [weight(bits)?, weight(bits)?]
                } else {
                    [colour; 2]
                });
            }
        }
        Some(())
    }
}

fn marking(bits: &mut Bits, idr: bool) -> Option<Marking> {
    if idr {
        bits.flag()?;
        return Some(Marking::Idr { long: bits.flag()? });
    }
    if !bits.flag()? {
        return Some(Marking::Sliding);
    }
    let mut marks = Vec::new();
    loop {
        marks.push(match bits.ue()? {
            0 => return Some(Marking::Marks(marks)),
            1 => Mark::DropShort(bits.ue()?),
            2 => Mark::DropLong(bits.ue()?),
            3 => Mark::MakeLong(bits.ue()?, bits.upto(15)?),
            4 => Mark::MostLong(bits.upto(16)?),
            5 => Mark::DropAll,
            6 => Mark::CurrentLong(bits.upto(15)?),
            _ => return None,
        });
        if marks.len() > 66 {
            return None;
        }
    }
}
