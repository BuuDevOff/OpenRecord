//! H.264's parameter sets (7.3.2.1 and 7.3.2.2).

use super::super::media::Colour;
use super::{vui, Bits};

/// The order of the 4x4 and 8x8 coefficients in the stream, as places in
/// rows (6.4.8, without fields).
const fn zigzag<const N: usize>(side: usize) -> [usize; N] {
    let mut order = [0; N];
    let (mut x, mut y, mut at) = (0, 0, 0);
    while at < N {
        order[at] = y * side + x;
        at += 1;
        let up = (x + y) % 2 == 0;
        if (up && x == side - 1) || (!up && x == 0 && y < side - 1) {
            y += 1;
        } else if (up && y == 0) || (!up && y == side - 1) {
            x += 1;
        } else if up {
            x += 1;
            y -= 1;
        } else {
            x -= 1;
            y += 1;
        }
    }
    order
}

const ZIGZAG_4: [usize; 16] = zigzag(4);
const ZIGZAG_8: [usize; 64] = zigzag(8);

/// Table 7-3 and 7-4, in the order of the stream: intra, then inter.
const DEFAULT_4: [[u8; 16]; 2] = [
    [
        6, 13, 13, 20, 20, 20, 28, 28, 28, 28, 32, 32, 32, 37, 37, 42,
    ],
    [
        10, 14, 14, 20, 20, 20, 24, 24, 24, 24, 27, 27, 27, 30, 30, 34,
    ],
];
const DEFAULT_8: [[u8; 64]; 2] = [
    [
        6, 10, 10, 13, 11, 13, 16, 16, 16, 16, 18, 18, 18, 18, 18, 23, 23, 23, 23, 23, 23, 25, 25,
        25, 25, 25, 25, 25, 27, 27, 27, 27, 27, 27, 27, 27, 29, 29, 29, 29, 29, 29, 29, 31, 31, 31,
        31, 31, 31, 33, 33, 33, 33, 33, 36, 36, 36, 36, 38, 38, 38, 40, 40, 42,
    ],
    [
        9, 13, 13, 15, 13, 15, 17, 17, 17, 17, 19, 19, 19, 19, 19, 21, 21, 21, 21, 21, 21, 22, 22,
        22, 22, 22, 22, 22, 24, 24, 24, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 27, 27, 27,
        27, 27, 27, 28, 28, 28, 28, 28, 30, 30, 30, 30, 32, 32, 32, 33, 33, 35,
    ],
];

/// The weights of the coefficients, in rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scaling {
    pub(crate) four: [[u8; 16]; 6],
    /// Of luma: intra, inter. Those of the chroma of 4:4:4 are not kept.
    pub(crate) eight: [[u8; 64]; 2],
}

impl Scaling {
    const FLAT: Self = Self {
        four: [[16; 16]; 6],
        eight: [[16; 64]; 2],
    };

    fn defaults() -> Self {
        let four = |kind: usize| in_rows(&DEFAULT_4[kind], &ZIGZAG_4);
        Self {
            four: [four(0), four(0), four(0), four(1), four(1), four(1)],
            eight: [0, 1].map(|kind| in_rows(&DEFAULT_8[kind], &ZIGZAG_8)),
        }
    }

    /// Read `eights` lists of 8x8 after those of 4x4 (7.3.2.1.1.1). One
    /// left out is the one before it, or, the first of its kind, that of
    /// `fallback` (table 7-2).
    fn read(bits: &mut Bits, eights: usize, fallback: &Self) -> Option<Self> {
        let defaults = Self::defaults();
        let mut lists = *fallback;
        for list in 0..6 {
            lists.four[list] = if bits.flag()? {
                read_list(bits, &ZIGZAG_4)?.unwrap_or(defaults.four[list])
            } else if list % 3 == 0 {
                fallback.four[list]
            } else {
                lists.four[list - 1]
            };
        }
        // Those of chroma, after the first two, are read over.
        let known = lists.eight.iter_mut().zip(defaults.eight).map(Some);
        for list in known.chain(std::iter::repeat_with(|| None)).take(eights) {
            if bits.flag()? {
                let read = read_list(bits, &ZIGZAG_8)?;
                if let Some((eight, default)) = list {
                    *eight = read.unwrap_or(default);
                }
            }
        }
        Some(lists)
    }
}

fn in_rows<const N: usize>(list: &[u8; N], order: &[usize; N]) -> [u8; N] {
    let mut rows = [0; N];
    for (&place, &weight) in order.iter().zip(list) {
        rows[place] = weight;
    }
    rows
}

/// One list; `Some(None)` when it says to use the default one.
#[allow(clippy::option_option)]
fn read_list<const N: usize>(bits: &mut Bits, order: &[usize; N]) -> Option<Option<[u8; N]>> {
    let mut list = [0; N];
    let (mut last, mut next) = (8_i32, 8_i32);
    for (place, weight) in list.iter_mut().enumerate() {
        if next != 0 {
            next = (last + bits.se()?).rem_euclid(256);
            if place == 0 && next == 0 {
                return Some(None);
            }
        }
        if next != 0 {
            last = next;
        }
        *weight = u8::try_from(last).ok()?;
    }
    Some(Some(in_rows(&list, order)))
}

/// How the order of the pictures is counted (8.2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OrderCount {
    /// By its low bits, this many.
    Lsb(u32),
    /// From an expected cycle.
    Cycle {
        always_zero: bool,
        non_ref: i32,
        bottom: i32,
        refs: Vec<i32>,
    },
    /// The order of decoding.
    Decoding,
}

/// A sequence parameter set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Sps {
    pub(crate) id: u8,
    pub(crate) profile: u8,
    constraints: u8,
    level: u8,
    pub(crate) chroma: u8,
    pub(crate) depth_luma: u8,
    pub(crate) depth_chroma: u8,
    scaling: Option<Scaling>,
    pub(crate) frame_num_bits: u32,
    pub(crate) count: OrderCount,
    pub(crate) max_refs: u8,
    pub(crate) gaps: bool,
    /// In macroblocks, of a frame.
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) frames_only: bool,
    pub(crate) adaptive: bool,
    pub(crate) direct_8x8: bool,
    /// What is shown of it: `x`, `y`, width and height, in pixels.
    pub(crate) shown: (u32, u32, u32, u32),
    pub(crate) colour: Colour,
    reorder: Option<u8>,
}

impl Sps {
    pub(crate) fn read(unit: &[u8]) -> Option<Self> {
        let mut bits = Bits::of(unit);
        bits.skip(8)?;
        let (profile, constraints, level) = (bits.byte(8)?, bits.byte(8)?, bits.byte(8)?);
        let id = bits.small(31)?;
        let (mut chroma, mut depth_luma, mut depth_chroma) = (1, 8, 8);
        let mut scaling = None;
        if matches!(
            profile,
            100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
        ) {
            chroma = bits.small(3)?;
            if chroma == 3 {
                bits.flag()?;
            }
            depth_luma = 8 + bits.small(6)?;
            depth_chroma = 8 + bits.small(6)?;
            bits.flag()?;
            if bits.flag()? {
                let eights = if chroma == 3 { 6 } else { 2 };
                scaling = Some(Scaling::read(&mut bits, eights, &Scaling::defaults())?);
            }
        }
        let frame_num_bits = 4 + bits.upto(12)?;
        let count = match bits.ue()? {
            0 => OrderCount::Lsb(4 + bits.upto(12)?),
            1 => OrderCount::Cycle {
                always_zero: bits.flag()?,
                non_ref: bits.se()?,
                bottom: bits.se()?,
                refs: {
                    let count = bits.upto(255)?;
                    (0..count).map(|_| bits.se()).collect::<Option<_>>()?
                },
            },
            2 => OrderCount::Decoding,
            _ => return None,
        };
        let max_refs = bits.small(16)?;
        let gaps = bits.flag()?;
        let width = u16::try_from(bits.upto(1_023)? + 1).ok()?;
        let units = u16::try_from(bits.upto(1_023)? + 1).ok()?;
        let frames_only = bits.flag()?;
        let height = units * if frames_only { 1 } else { 2 };
        let adaptive = !frames_only && bits.flag()?;
        let direct_8x8 = bits.flag()?;
        let mut crop = [0; 4];
        if bits.flag()? {
            for side in &mut crop {
                *side = bits.upto(16_384)?;
            }
        }
        let across = if matches!(chroma, 1 | 2) { 2 } else { 1 };
        let down = if chroma == 1 { 2 } else { 1 } * if frames_only { 1 } else { 2 };
        let [left, right, top, bottom] = crop;
        let shown = (
            left * across,
            top * down,
            (u32::from(width) * 16).checked_sub((left + right) * across)?,
            (u32::from(height) * 16).checked_sub((top + bottom) * down)?,
        );
        if shown.2 == 0 || shown.3 == 0 {
            return None;
        }
        let (mut colour, mut reorder) = (Colour::default(), None);
        if bits.flag()? {
            colour = vui::colour(&mut bits).unwrap_or_default();
            reorder = vui::h264_reorder(&mut bits);
        }
        Some(Self {
            id,
            profile,
            constraints,
            level,
            chroma,
            depth_luma,
            depth_chroma,
            scaling,
            frame_num_bits,
            count,
            max_refs,
            gaps,
            width,
            height,
            frames_only,
            adaptive,
            direct_8x8,
            shown,
            colour,
            reorder,
        })
    }

    /// Pictures stored ahead of one shown before them, at most.
    pub(crate) fn ahead(&self) -> usize {
        if self.count == OrderCount::Decoding || self.profile == 66 {
            return 0;
        }
        if let Some(said) = self.reorder {
            return usize::from(said);
        }
        // An all-intra profile (A.2).
        if matches!(self.profile, 44 | 86 | 100 | 110 | 122 | 244) && self.constraints & 0x10 != 0 {
            return 0;
        }
        self.stored()
    }

    /// Pairs of blocks are at least 8 pixels wide (table A-4).
    #[cfg(target_os = "linux")]
    pub(crate) const fn small_pairs(&self) -> bool {
        self.level >= 31
    }

    /// Pictures a decoder keeps at this level (table A-1).
    fn stored(&self) -> usize {
        let macroblocks = match self.level {
            // 1b is 9, or 11 with a flag.
            0..=10 => 396,
            11 if self.constraints & 0x10 != 0 => 396,
            11 => 900,
            12 | 13 | 20 => 2_376,
            21 => 4_752,
            22 | 30 => 8_100,
            31 => 18_000,
            32 => 20_480,
            40 | 41 => 32_768,
            42 => 34_816,
            50 => 110_400,
            51 | 52 => 184_320,
            _ => 696_320,
        };
        let picture = usize::from(self.width) * usize::from(self.height);
        (macroblocks / picture).clamp(1, 16)
    }
}

/// A picture parameter set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Pps {
    pub(crate) cabac: bool,
    /// Each slice says where its bottom field is.
    pub(crate) bottom_counts: bool,
    pub(crate) active: [u8; 2],
    pub(crate) weighted: bool,
    pub(crate) bipred: u8,
    pub(crate) qp: i8,
    pub(crate) qs: i8,
    pub(crate) chroma_qp: [i8; 2],
    pub(crate) deblocking: bool,
    pub(crate) constrained_intra: bool,
    pub(crate) redundant: bool,
    pub(crate) transform_8x8: bool,
    pub(crate) scaling: Scaling,
}

impl Pps {
    /// The set's own identifier and that of its sequence.
    pub(crate) fn ids(unit: &[u8]) -> Option<(u8, u8)> {
        let mut bits = Bits::of(unit);
        bits.skip(8)?;
        Some((bits.small(255)?, bits.small(31)?))
    }

    /// Read `unit`, a set for `sps`. `None` also for what no decoder here
    /// has: groups of slices.
    pub(crate) fn read(unit: &[u8], sps: &Sps) -> Option<Self> {
        let mut bits = Bits::of(unit);
        bits.skip(8)?;
        bits.ue()?;
        bits.ue()?;
        let cabac = bits.flag()?;
        let bottom_counts = bits.flag()?;
        if bits.ue()? != 0 {
            return None;
        }
        let active = [bits.small(31)? + 1, bits.small(31)? + 1];
        let weighted = bits.flag()?;
        let bipred = bits.byte(2)?;
        let (qp, qs, chroma_qp) = (bits.signed()?, bits.signed()?, bits.signed()?);
        let (deblocking, constrained_intra, redundant) = (bits.flag()?, bits.flag()?, bits.flag()?);
        let mut set = Self {
            cabac,
            bottom_counts,
            active,
            weighted,
            bipred,
            qp,
            qs,
            chroma_qp: [chroma_qp; 2],
            deblocking,
            constrained_intra,
            redundant,
            transform_8x8: false,
            scaling: sps.scaling.unwrap_or(Scaling::FLAT),
        };
        if bits.more() {
            set.transform_8x8 = bits.flag()?;
            if bits.flag()? {
                let eights = match (set.transform_8x8, sps.chroma) {
                    (false, _) => 0,
                    (true, 3) => 6,
                    (true, _) => 2,
                };
                let fallback = sps.scaling.unwrap_or_else(Scaling::defaults);
                set.scaling = Scaling::read(&mut bits, eights, &fallback)?;
            }
            set.chroma_qp[1] = bits.signed()?;
        }
        Some(set)
    }
}
