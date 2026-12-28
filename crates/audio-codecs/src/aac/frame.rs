//! One AAC-LC frame: its windows, its quantized lines and its bits
//! (`raw_data_block` of ISO/IEC 14496-3, 4.4.2.1).

// Lines, bits and scale factors: small numbers, clamped before a cast.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use super::coding::{
    costs, scale_bits, sections, write_lines, write_scale, write_sections, Bits, MOST,
};
use super::model::Band;
use super::tables::{LONG_BANDS, SHORT_BANDS};

/// Lines of a long window, and samples a frame moves on.
pub const LONG: usize = 1024;
/// Lines of a short window; a frame has eight.
pub const SHORT: usize = 128;
/// The scale factor of a step of one.
const UNIT: i32 = 100;
/// Two scale factors in a row differ by this much at most.
const REACH: i32 = 60;
/// Added before cutting to a whole number.
const ROUNDING: f32 = 0.4054;

/// The windows of a frame, with the standard's numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sequence {
    /// One long window.
    Long = 0,
    /// A long one that ends short.
    Start = 1,
    /// Eight short ones.
    Short = 2,
    /// A long one that begins short.
    Stop = 3,
}

/// The bands of a frame: groups of windows, each with the same bands.
#[derive(Debug, Clone)]
pub struct Layout {
    pub sequence: Sequence,
    /// Windows in each group.
    pub groups: Vec<usize>,
    /// Bands coded in each group.
    pub bands: usize,
    /// Edges of all bands, group after group, in the order lines are coded.
    pub edges: Vec<usize>,
}

/// The edges of a window's bands.
pub const fn window_bands(short: bool) -> &'static [usize] {
    if short {
        &SHORT_BANDS
    } else {
        &LONG_BANDS
    }
}

impl Layout {
    /// The first `bands` bands of windows grouped as `groups` says.
    pub fn new(sequence: Sequence, groups: Vec<usize>, bands: usize) -> Self {
        let table = window_bands(sequence == Sequence::Short);
        let mut edges = vec![0];
        let mut at = 0;
        for windows in &groups {
            for edge in table[..=bands].windows(2) {
                at += (edge[1] - edge[0]) * windows;
                edges.push(at);
            }
        }
        Self {
            sequence,
            groups,
            bands,
            edges,
        }
    }

    pub fn is_short(&self) -> bool {
        self.sequence == Sequence::Short
    }

    /// The lines of all windows in the order they are coded.
    pub fn arrange(&self, spectrum: &[f32]) -> Vec<f32> {
        let table = window_bands(self.is_short());
        let mut lines = Vec::with_capacity(LONG);
        let mut first = 0;
        for &windows in &self.groups {
            for edge in table[..=self.bands].windows(2) {
                for window in first..first + windows {
                    lines.extend_from_slice(&spectrum[window * SHORT..][edge[0]..edge[1]]);
                }
            }
            first += windows;
        }
        lines
    }

    /// The lines of each band.
    pub fn split<'a>(&'a self, lines: &'a [f32]) -> impl Iterator<Item = &'a [f32]> {
        self.edges.windows(2).map(|edge| &lines[edge[0]..edge[1]])
    }

    /// Bits of the length of a section.
    fn length_bits(&self) -> u32 {
        if self.is_short() {
            3
        } else {
            5
        }
    }

    fn write(&self, bits: &mut Bits) {
        bits.put(0, 1);
        bits.put(self.sequence as u32, 2);
        bits.put(0, 1); // sine windows
        let bands = self.bands as u32;
        if self.is_short() {
            bits.put(bands, 4);
            // One bit per window but the first: whether it is in the group
            // of the window before.
            let joined = self.groups.iter().fold(0, |joined, windows| {
                joined << windows | ((1 << (windows - 1)) - 1)
            });
            bits.put(joined, 7);
        } else {
            bits.put(bands, 6);
            bits.put(0, 1); // no prediction
        }
    }
}

/// The lines of a channel, ready to be quantized.
#[derive(Debug)]
pub struct Source {
    lines: Vec<f32>,
    /// The sizes of the lines to the power of 3/4.
    powers: Vec<f32>,
    pub bands: Vec<Band>,
}

impl Source {
    pub fn new(lines: Vec<f32>, bands: Vec<Band>) -> Self {
        let powers = lines
            .iter()
            .map(|x| {
                let root = x.abs().sqrt();
                root * root.sqrt()
            })
            .collect();
        Self {
            lines,
            powers,
            bands,
        }
    }

    /// The scale factor of each band that is [`Band::allowed`] so much
    /// noise; `None` for one that may be left out.
    fn scales(&self, layout: &Layout, loud: f32) -> Vec<Option<i32>> {
        let mut scales: Vec<Option<i32>> = self
            .bands
            .iter()
            .zip(layout.edges.windows(2))
            .map(|(band, edge)| {
                let allowed = band.allowed(loud);
                if band.energy <= allowed {
                    return None;
                }
                // A step s makes 4/27 s^1.5 |x|^0.5 of noise on a line x.
                let step = (allowed * 6.75 / band.roots).log2() * (2.0 / 3.0);
                let largest = self.powers[edge[0]..edge[1]]
                    .iter()
                    .fold(0.0_f32, |most, &power| most.max(power));
                // The largest value must stay one the codes can hold.
                let coarse = (largest / (MOST - 1) as f32).log2() * (4.0 / 3.0);
                let scale = (4.0 * step).round().max((4.0 * coarse).ceil());
                Some((scale as i32 + UNIT).clamp(0, 255))
            })
            .collect();
        let most = scales.iter().flatten().max().copied().unwrap_or(0);
        for scale in scales.iter_mut().flatten() {
            *scale = (*scale).max(most - REACH);
        }
        scales
    }

    /// The channel with the noise its bands allow at `loud`.
    pub fn quantize(&self, layout: &Layout, loud: f32) -> Coded {
        let scales = self.scales(layout, loud);
        let mut values = vec![0; self.lines.len()];
        for (scale, edge) in scales.iter().zip(layout.edges.windows(2)) {
            let Some(scale) = scale else { continue };
            let factor = (-0.1875 * (scale - UNIT) as f32).exp2();
            for n in edge[0]..edge[1] {
                let value = (self.powers[n] * factor + ROUNDING) as i32;
                values[n] = if self.lines[n] < 0.0 { -value } else { value };
            }
        }
        Coded::new(
            layout,
            scales.into_iter().map(Option::unwrap_or_default),
            values,
        )
    }
}

/// A quantized channel.
#[derive(Debug, Clone)]
pub struct Coded {
    /// The scale factor of each band; without meaning for one of zeros.
    pub scales: Vec<i32>,
    /// The codebook of each band.
    pub books: Vec<u8>,
    pub values: Vec<i32>,
    /// Bits of all that [`Self::write`] writes.
    pub bits: u32,
}

impl Coded {
    pub fn new(layout: &Layout, scales: impl Iterator<Item = i32>, values: Vec<i32>) -> Self {
        let costs: Vec<_> = layout
            .edges
            .windows(2)
            .map(|edge| costs(&values[edge[0]..edge[1]]))
            .collect();
        let mut books = Vec::with_capacity(costs.len());
        // The global gain and the three flags.
        let mut bits = 8 + 3;
        for group in costs.chunks(layout.bands.max(1)) {
            let (chosen, spent) = sections(group, layout.length_bits());
            books.extend(chosen);
            bits += spent;
        }
        // Zeros in the codebook of their neighbours, to save a section, need
        // a scale factor too: that of the band before.
        let mut scales: Vec<i32> = scales.collect();
        let zeros = |n: usize| costs[n][0].is_some();
        let mut last = (0..scales.len())
            .find(|&n| !zeros(n))
            .map_or(UNIT, |n| scales[n]);
        for (n, scale) in scales.iter_mut().enumerate() {
            if zeros(n) {
                *scale = last;
            }
            last = *scale;
        }
        let mut coded = Self {
            scales,
            books,
            values,
            bits,
        };
        coded.bits += coded.steps().map(scale_bits).sum::<u32>();
        coded
    }

    /// The scale factors that are written.
    fn written(&self) -> impl Iterator<Item = i32> + '_ {
        let bands = self.books.iter().zip(&self.scales);
        bands
            .filter(|(book, _)| **book != 0)
            .map(|(_, scale)| *scale)
    }

    fn global_gain(&self) -> i32 {
        self.written().next().unwrap_or(UNIT)
    }

    fn steps(&self) -> impl Iterator<Item = i32> + '_ {
        let before = std::iter::once(self.global_gain()).chain(self.written());
        self.written().zip(before).map(|(scale, last)| scale - last)
    }

    /// `individual_channel_stream`; `alone` with the windows' description.
    pub fn write(&self, bits: &mut Bits, layout: &Layout, alone: bool) {
        bits.put(self.global_gain().unsigned_abs(), 8);
        if alone {
            layout.write(bits);
        }
        for books in self.books.chunks(layout.bands.max(1)) {
            write_sections(bits, books, layout.length_bits());
        }
        for step in self.steps() {
            write_scale(bits, step);
        }
        bits.put(0, 3); // no pulses, no noise shaping, no gain control
        for (book, edge) in self.books.iter().zip(layout.edges.windows(2)) {
            write_lines(bits, usize::from(*book), &self.values[edge[0]..edge[1]]);
        }
    }
}

/// The bits of a frame but those of its channels, for its `middle` bands.
pub fn overhead(layout: &Layout, middle: Option<&[bool]>) -> u32 {
    let mut bits = 3 + 4 + 3 + if layout.is_short() { 15 } else { 11 };
    if let Some(middle) = middle {
        bits += 3;
        if mixed(middle) {
            bits += middle.len() as u32;
        }
    }
    bits
}

/// Whether some bands are coded as middle and side, and some are not.
fn mixed(middle: &[bool]) -> bool {
    middle.windows(2).any(|pair| pair[0] != pair[1])
}

/// The packet of one channel, or of two in the same windows, `middle`
/// telling which bands of the two hold their half sum and half difference.
pub fn write_frame(layout: &Layout, channels: &[Coded], middle: &[bool]) -> Vec<u8> {
    let mut bits = Bits::default();
    if let [alone] = channels {
        bits.put(0, 3 + 4);
        alone.write(&mut bits, layout, true);
    } else {
        bits.put(1, 3);
        bits.put(0, 4);
        bits.put(1, 1); // the same windows
        layout.write(&mut bits);
        if mixed(middle) {
            bits.put(1, 2);
            for &band in middle {
                bits.put(u32::from(band), 1);
            }
        } else {
            bits.put(if middle.first() == Some(&true) { 2 } else { 0 }, 2);
        }
        for channel in channels {
            channel.write(&mut bits, layout, false);
        }
    }
    bits.put(7, 3);
    bits.finish()
}
