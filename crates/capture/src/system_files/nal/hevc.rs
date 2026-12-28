//! HEVC's parameter sets (7.3.2.2 and 7.3.2.3).

use super::super::media::Colour;
use super::{vui, Bits};

/// Table 7-6, in the order of the stream: intra, then inter.
const DEFAULT_8: [[u8; 64]; 2] = [
    [
        16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 16, 17, 16, 17, 18, 17, 18, 18, 17, 18, 21, 19,
        20, 21, 20, 19, 21, 24, 22, 22, 24, 24, 22, 22, 24, 25, 25, 27, 30, 27, 25, 25, 29, 31, 35,
        35, 31, 29, 36, 41, 44, 41, 36, 47, 54, 54, 47, 65, 70, 65, 88, 88, 115,
    ],
    [
        16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 17, 17, 17, 17, 18, 18, 18, 18, 18, 18, 20, 20,
        20, 20, 20, 20, 20, 24, 24, 24, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 28, 28, 28,
        28, 28, 28, 33, 33, 33, 33, 33, 41, 41, 41, 41, 54, 54, 54, 71, 71, 91,
    ],
];

/// The weights of the coefficients, in the order of the stream. Of the
/// 32x32 blocks, lists 0 and 3 are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scaling {
    pub(crate) four: [[u8; 16]; 6],
    /// Of blocks of 8, 16 and 32.
    pub(crate) eight: [[[u8; 64]; 6]; 3],
    /// The first weight of blocks of 16 and 32.
    pub(crate) first: [[u8; 6]; 2],
}

impl Scaling {
    fn defaults() -> Self {
        let kinds = [0, 0, 0, 1, 1, 1].map(|kind: usize| DEFAULT_8[kind]);
        Self {
            four: [[16; 16]; 6],
            eight: [kinds; 3],
            first: [[16; 6]; 2],
        }
    }

    /// `scaling_list_data()` (7.3.4).
    fn read(bits: &mut Bits) -> Option<Self> {
        let defaults = Self::defaults();
        let mut lists = defaults;
        for size in 0..4_usize {
            let step = if size == 3 { 3 } else { 1 };
            for list in (0..6_usize).step_by(step) {
                if !bits.flag()? {
                    let back = usize::from(bits.small(5)?) * step;
                    let from = list.checked_sub(back)?;
                    let source = if back == 0 { &defaults } else { &lists };
                    if size == 0 {
                        lists.four[list] = source.four[from];
                    } else {
                        let weights = source.eight[size - 1][from];
                        let first = (size > 1).then(|| source.first[size - 2][from]);
                        lists.eight[size - 1][list] = weights;
                        if let Some(first) = first {
                            lists.first[size - 2][list] = first;
                        }
                    }
                    continue;
                }
                let mut next = 8;
                if size > 1 {
                    next = (8 + bits.se()?).rem_euclid(256);
                    lists.first[size - 2][list] = u8::try_from(next).ok()?;
                }
                let out = if size == 0 {
                    &mut lists.four[list][..]
                } else {
                    &mut lists.eight[size - 1][list][..]
                };
                for weight in out {
                    next = (next + bits.se()?).rem_euclid(256);
                    *weight = u8::try_from(next).ok()?;
                }
            }
        }
        Some(lists)
    }
}

/// The pictures a picture may predict from, by how far their order counts
/// are (7.4.8): those before it, nearest first, then those after; and
/// whether the picture itself uses each.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ShortSet {
    pub(crate) before: Vec<(i32, bool)>,
    pub(crate) after: Vec<(i32, bool)>,
}

impl ShortSet {
    fn len(&self) -> usize {
        self.before.len() + self.after.len()
    }

    /// `st_ref_pic_set(index)`, after the sets of the sequence, `known`.
    /// `slice`: it is in a slice, whose index is their count.
    pub(crate) fn read(bits: &mut Bits, known: &[Self], slice: bool) -> Option<Self> {
        if known.is_empty() || !bits.flag()? {
            let (before, after) = (bits.upto(16)?, bits.upto(16)?);
            let side = |bits: &mut Bits, count: u32, sign: i32| {
                let mut at = 0;
                (0..count)
                    .map(|_| {
                        at += i32::try_from(bits.upto(32_767)?).ok()? + 1;
                        Some((sign * at, bits.flag()?))
                    })
                    .collect::<Option<Vec<_>>>()
            };
            let set = Self {
                before: side(bits, before, -1)?,
                after: side(bits, after, 1)?,
            };
            return (set.len() <= 16).then_some(set);
        }
        let back = if slice { bits.ue()? as usize + 1 } else { 1 };
        let from = &known[known.len().checked_sub(back)?];
        let negative = bits.flag()?;
        let delta = i32::try_from(bits.upto(32_767)?).ok()? + 1;
        let delta = if negative { -delta } else { delta };
        // Every picture of the other set, then the one that has it.
        let all: Vec<i32> = from
            .before
            .iter()
            .chain(&from.after)
            .map(|&(at, _)| at)
            .chain([0])
            .collect();
        let mut set = Self::default();
        for at in all {
            let used = bits.flag()?;
            if !used && !bits.flag()? {
                continue;
            }
            let at = at.checked_add(delta)?;
            match at {
                0 => {}
                ..0 => set.before.push((at, used)),
                1.. => set.after.push((at, used)),
            }
        }
        set.before.sort_by_key(|&(at, _)| -at);
        set.after.sort_by_key(|&(at, _)| at);
        (set.len() <= 16).then_some(set)
    }
}

/// Samples kept as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PcmBlocks {
    pub(crate) luma: u8,
    pub(crate) chroma: u8,
    /// Both less 3, as they are sent.
    pub(crate) smallest: u8,
    pub(crate) range: u8,
    pub(crate) unfiltered: bool,
}

/// A sequence parameter set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Sps {
    pub(crate) id: u8,
    pub(crate) chroma: u8,
    pub(crate) separate: bool,
    pub(crate) size: (u16, u16),
    /// What is shown of it: `x`, `y`, width and height, in pixels.
    pub(crate) shown: (u32, u32, u32, u32),
    pub(crate) depth_luma: u8,
    pub(crate) depth_chroma: u8,
    pub(crate) lsb_bits: u32,
    /// Pictures kept, and stored ahead of one shown before them.
    pub(crate) stored: u8,
    pub(crate) ahead: u8,
    /// Less 3, 2, 0: as they are sent.
    pub(crate) smallest_block: u8,
    pub(crate) block_range: u8,
    pub(crate) smallest_transform: u8,
    pub(crate) transform_range: u8,
    pub(crate) depth_inter: u8,
    pub(crate) depth_intra: u8,
    pub(crate) scaling: Option<Scaling>,
    pub(crate) asymmetric: bool,
    pub(crate) offsets: bool,
    pub(crate) pcm: Option<PcmBlocks>,
    pub(crate) sets: Vec<ShortSet>,
    /// Long-term pictures: their low bits, and whether each is used.
    pub(crate) long: Option<Vec<(u32, bool)>>,
    pub(crate) temporal: bool,
    pub(crate) strong_intra: bool,
    pub(crate) colour: Colour,
}

impl Sps {
    #[allow(clippy::too_many_lines)] // The fields, in the order of the text.
    pub(crate) fn read(unit: &[u8]) -> Option<Self> {
        let mut bits = Bits::of(unit);
        // The header, and the set of the layers.
        bits.skip(16 + 4)?;
        let layers = bits.bits(3)?;
        if layers > 6 {
            return None;
        }
        bits.skip(1)?;
        profile(&mut bits, layers)?;
        let id = bits.small(15)?;
        let chroma = bits.small(3)?;
        let separate = chroma == 3 && bits.flag()?;
        let size = (
            u16::try_from(bits.ue()?).ok()?,
            u16::try_from(bits.ue()?).ok()?,
        );
        let mut crop = [0; 4];
        if bits.flag()? {
            for side in &mut crop {
                *side = bits.upto(16_384)?;
            }
        }
        let across = if matches!(chroma, 1 | 2) { 2 } else { 1 };
        let down = if chroma == 1 { 2 } else { 1 };
        let [left, right, top, bottom] = crop;
        let shown = (
            left * across,
            top * down,
            u32::from(size.0).checked_sub((left + right) * across)?,
            u32::from(size.1).checked_sub((top + bottom) * down)?,
        );
        if shown.2 == 0 || shown.3 == 0 {
            return None;
        }
        let (depth_luma, depth_chroma) = (8 + bits.small(8)?, 8 + bits.small(8)?);
        let lsb_bits = 4 + bits.upto(12)?;
        let first = if bits.flag()? { 0 } else { layers };
        let (mut stored, mut ahead) = (1, 0);
        for _ in first..=layers {
            stored = bits.small(15)? + 1;
            ahead = bits.small(15)?;
            bits.ue()?;
        }
        let blocks = [
            bits.small(3)?,
            bits.small(3)?,
            bits.small(3)?,
            bits.small(3)?,
        ];
        let (depth_inter, depth_intra) = (bits.small(4)?, bits.small(4)?);
        let scaling = if !bits.flag()? {
            None
        } else if bits.flag()? {
            Some(Scaling::read(&mut bits)?)
        } else {
            Some(Scaling::defaults())
        };
        let (asymmetric, offsets) = (bits.flag()?, bits.flag()?);
        let pcm = if bits.flag()? {
            Some(PcmBlocks {
                luma: bits.byte(4)? + 1,
                chroma: bits.byte(4)? + 1,
                smallest: bits.small(2)?,
                range: bits.small(2)?,
                unfiltered: bits.flag()?,
            })
        } else {
            None
        };
        let count = bits.upto(64)?;
        let mut sets = Vec::new();
        for _ in 0..count {
            let set = ShortSet::read(&mut bits, &sets, false)?;
            sets.push(set);
        }
        let long = if bits.flag()? {
            let count = bits.upto(32)?;
            let read = |_| Some((bits.bits(lsb_bits)?, bits.flag()?));
            Some((0..count).map(read).collect::<Option<_>>()?)
        } else {
            None
        };
        let (temporal, strong_intra) = (bits.flag()?, bits.flag()?);
        let colour = if bits.flag()? {
            vui::colour(&mut bits).unwrap_or_default()
        } else {
            Colour::default()
        };
        let [smallest_block, block_range, smallest_transform, transform_range] = blocks;
        Some(Self {
            id,
            chroma,
            separate,
            size,
            shown,
            depth_luma,
            depth_chroma,
            lsb_bits,
            stored,
            ahead,
            smallest_block,
            block_range,
            smallest_transform,
            transform_range,
            depth_inter,
            depth_intra,
            scaling,
            asymmetric,
            offsets,
            pcm,
            sets,
            long,
            temporal,
            strong_intra,
            colour,
        })
    }

    /// The side of its largest blocks, in bits.
    pub(crate) fn block_bits(&self) -> u32 {
        u32::from(self.smallest_block) + 3 + u32::from(self.block_range)
    }

    /// How many of those a picture has.
    pub(crate) fn blocks(&self) -> u32 {
        let side = 1 << self.block_bits();
        u32::from(self.size.0).div_ceil(side) * u32::from(self.size.1).div_ceil(side)
    }
}

/// `profile_tier_level()` (7.3.3).
fn profile(bits: &mut Bits, layers: u32) -> Option<()> {
    bits.skip(88 + 8)?;
    let present = (0..layers)
        .map(|_| Some((bits.flag()?, bits.flag()?)))
        .collect::<Option<Vec<_>>>()?;
    if layers > 0 {
        bits.skip(2 * (8 - layers as usize))?;
    }
    for (profile, level) in present {
        bits.skip(if profile { 88 } else { 0 } + if level { 8 } else { 0 })?;
    }
    Some(())
}

/// A picture parameter set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Pps {
    pub(crate) dependent: bool,
    pub(crate) output_flag: bool,
    pub(crate) extra_bits: u8,
    pub(crate) hide_signs: bool,
    pub(crate) cabac_init: bool,
    pub(crate) active: [u8; 2],
    pub(crate) qp: i8,
    pub(crate) constrained_intra: bool,
    pub(crate) skip_transform: bool,
    /// How deep the quantiser changes, when it does.
    pub(crate) qp_depth: Option<u8>,
    pub(crate) chroma_qp: [i8; 2],
    pub(crate) slice_chroma_qp: bool,
    pub(crate) weighted: bool,
    pub(crate) biweighted: bool,
    pub(crate) bypass: bool,
    /// The widths of the columns and the heights of the rows, less one, and
    /// whether filters cross them.
    pub(crate) tiles: Option<(Vec<u16>, Vec<u16>, bool)>,
    pub(crate) wavefront: bool,
    pub(crate) across_slices: bool,
    pub(crate) override_deblocking: bool,
    pub(crate) no_deblocking: bool,
    pub(crate) deblocking: (i8, i8),
    pub(crate) scaling: Option<Scaling>,
    pub(crate) list_changes: bool,
    pub(crate) merge_level: u8,
    pub(crate) header_extension: bool,
}

impl Pps {
    /// The set's own identifier and that of its sequence.
    pub(crate) fn ids(unit: &[u8]) -> Option<(u8, u8)> {
        let mut bits = Bits::of(unit);
        bits.skip(16)?;
        Some((bits.small(63)?, bits.small(15)?))
    }

    /// Read `unit`, a set for `sps`.
    pub(crate) fn read(unit: &[u8], sps: &Sps) -> Option<Self> {
        let mut bits = Bits::of(unit);
        bits.skip(16)?;
        bits.ue()?;
        bits.ue()?;
        let (dependent, output_flag) = (bits.flag()?, bits.flag()?);
        let extra_bits = bits.byte(3)?;
        let (hide_signs, cabac_init) = (bits.flag()?, bits.flag()?);
        let active = [bits.small(14)? + 1, bits.small(14)? + 1];
        let qp = bits.signed()?;
        let (constrained_intra, skip_transform) = (bits.flag()?, bits.flag()?);
        let qp_depth = if bits.flag()? {
            Some(bits.small(3)?)
        } else {
            None
        };
        let chroma_qp = [bits.signed()?, bits.signed()?];
        let slice_chroma_qp = bits.flag()?;
        let (weighted, biweighted, bypass) = (bits.flag()?, bits.flag()?, bits.flag()?);
        let (tiled, wavefront) = (bits.flag()?, bits.flag()?);
        let tiles = if tiled {
            Some(tiles(&mut bits, sps)?)
        } else {
            None
        };
        let across_slices = bits.flag()?;
        let (mut override_deblocking, mut no_deblocking) = (false, false);
        let mut deblocking = (0, 0);
        if bits.flag()? {
            override_deblocking = bits.flag()?;
            no_deblocking = bits.flag()?;
            if !no_deblocking {
                deblocking = (bits.signed()?, bits.signed()?);
            }
        }
        let scaling = if bits.flag()? {
            Some(Scaling::read(&mut bits)?)
        } else {
            sps.scaling
        };
        Some(Self {
            dependent,
            output_flag,
            extra_bits,
            hide_signs,
            cabac_init,
            active,
            qp,
            constrained_intra,
            skip_transform,
            qp_depth,
            chroma_qp,
            slice_chroma_qp,
            weighted,
            biweighted,
            bypass,
            tiles,
            wavefront,
            across_slices,
            override_deblocking,
            no_deblocking,
            deblocking,
            scaling,
            list_changes: bits.flag()?,
            merge_level: bits.small(4)?,
            header_extension: bits.flag()?,
        })
    }
}

fn tiles(bits: &mut Bits, sps: &Sps) -> Option<(Vec<u16>, Vec<u16>, bool)> {
    let side = 1_u32 << sps.block_bits();
    // As many as VA-API and the levels have room for.
    let counts = [bits.upto(19)?, bits.upto(21)?];
    let sides = [
        u32::from(sps.size.0).div_ceil(side),
        u32::from(sps.size.1).div_ceil(side),
    ];
    let mut all = [Vec::new(), Vec::new()];
    if bits.flag()? {
        for ((parts, count), whole) in all.iter_mut().zip(counts).zip(sides) {
            let place = |part: u32| (part * whole) / (count + 1);
            for part in 0..count {
                let size = (place(part + 1) - place(part)).checked_sub(1)?;
                parts.push(u16::try_from(size).ok()?);
            }
        }
    } else {
        for (parts, count) in all.iter_mut().zip(counts) {
            for _ in 0..count {
                parts.push(u16::try_from(bits.ue()?).ok()?);
            }
        }
    }
    // The last ones are what is left.
    for (parts, whole) in all.iter_mut().zip(sides) {
        let taken: u32 = parts.iter().map(|&part| u32::from(part) + 1).sum();
        parts.push(u16::try_from(whole.checked_sub(taken + 1)?).ok()?);
    }
    let [columns, rows] = all;
    Some((columns, rows, bits.flag()?))
}
