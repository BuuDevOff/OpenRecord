//! From quantized lines to bits: the Huffman codebooks of each band and the
//! sections they are written in (ISO/IEC 14496-3, 4.6.3).

use super::tables::{
    Code, SCALEFACTOR, SPECTRAL_1, SPECTRAL_10, SPECTRAL_11, SPECTRAL_2, SPECTRAL_3, SPECTRAL_4,
    SPECTRAL_5, SPECTRAL_6, SPECTRAL_7, SPECTRAL_8, SPECTRAL_9,
};

/// Largest quantized value the escape codes hold.
pub const MOST: i32 = 8_191;
/// Codebooks: 0 for a band of zeros, then the 11 spectral ones.
pub const BOOKS: usize = 12;
/// The codebook with escape codes.
const ESCAPES: usize = 11;

/// Bits, written from the most significant on.
#[derive(Debug, Default)]
pub struct Bits {
    bytes: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    /// The low `count` bits of `value`, at most 32.
    pub fn put(&mut self, value: u32, count: u32) {
        self.held = self.held << count | u64::from(value) & ((1 << count) - 1);
        self.count += count;
        while self.count >= 8 {
            self.count -= 8;
            #[allow(clippy::cast_possible_truncation)] // The byte on top.
            self.bytes.push((self.held >> self.count) as u8);
        }
    }

    fn code(&mut self, code: Code) {
        self.put(code >> 8, code & 0xFF);
    }

    /// Bits written so far.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.bytes.len() * 8 + self.count as usize
    }

    /// The bytes, the last one filled up with zeros.
    pub fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.put(0, 8 - self.count);
        }
        self.bytes
    }
}

/// How a codebook reads its lines.
struct Book {
    codes: &'static [Code],
    /// Lines per code.
    lines: usize,
    /// Largest value.
    most: u32,
    /// Whether the code holds the signs.
    signed: bool,
}

const fn book(codes: &'static [Code], lines: usize, most: u32, signed: bool) -> Book {
    Book {
        codes,
        lines,
        most,
        signed,
    }
}

static TABLE: [Book; ESCAPES] = [
    book(&SPECTRAL_1, 4, 1, true),
    book(&SPECTRAL_2, 4, 1, true),
    book(&SPECTRAL_3, 4, 2, false),
    book(&SPECTRAL_4, 4, 2, false),
    book(&SPECTRAL_5, 2, 4, true),
    book(&SPECTRAL_6, 2, 4, true),
    book(&SPECTRAL_7, 2, 7, false),
    book(&SPECTRAL_8, 2, 7, false),
    book(&SPECTRAL_9, 2, 12, false),
    book(&SPECTRAL_10, 2, 12, false),
    book(&SPECTRAL_11, 2, 16, false),
];

impl Book {
    /// The code of `lines`, whose values fit the codebook.
    fn code(&self, lines: &[i32]) -> Code {
        let base = if self.signed {
            2 * self.most + 1
        } else {
            self.most + 1
        };
        let index = lines.iter().fold(0, |index, &line| {
            let digit = if self.signed {
                line.saturating_add_unsigned(self.most).unsigned_abs()
            } else {
                line.unsigned_abs().min(self.most)
            };
            index * base + digit
        });
        self.codes[index as usize]
    }
}

/// Bits of the escape sequence of `value`, from 16 on.
const fn escape_bits(value: u32) -> u32 {
    2 * value.ilog2() - 3
}

/// Bits `lines` take in each codebook; `None` where a value does not fit.
pub fn costs(lines: &[i32]) -> [Option<u32>; BOOKS] {
    let largest = lines.iter().map(|line| line.unsigned_abs()).max();
    let largest = largest.unwrap_or(0);
    let mut costs = [None; BOOKS];
    if largest == 0 {
        costs[0] = Some(0);
    }
    let signs = u32::try_from(lines.iter().filter(|&&line| line != 0).count()).unwrap_or(0);
    for (cost, (number, book)) in costs[1..].iter_mut().zip((1..).zip(&TABLE)) {
        if largest > book.most && number != ESCAPES {
            continue;
        }
        let codes: u32 = lines
            .chunks_exact(book.lines)
            .map(|chunk| book.code(chunk) & 0xFF)
            .sum();
        let escapes: u32 = if number == ESCAPES {
            lines
                .iter()
                .map(|line| line.unsigned_abs())
                .filter(|&value| value > 15)
                .map(escape_bits)
                .sum()
        } else {
            0
        };
        *cost = Some(codes + escapes + if book.signed { 0 } else { signs });
    }
    costs
}

/// Write `lines` in codebook `number`.
pub fn write_lines(bits: &mut Bits, number: usize, lines: &[i32]) {
    if number == 0 {
        return;
    }
    let book = &TABLE[number - 1];
    for chunk in lines.chunks_exact(book.lines) {
        bits.code(book.code(chunk));
        if !book.signed {
            for &line in chunk.iter().filter(|&&line| line != 0) {
                bits.put(u32::from(line < 0), 1);
            }
        }
        if number == ESCAPES {
            for value in chunk.iter().map(|line| line.unsigned_abs()) {
                if value > 15 {
                    let low = value.ilog2();
                    // `low - 4` ones and a zero, then the bits under the
                    // highest one.
                    bits.put((1 << (low - 3)) - 2, low - 3);
                    bits.put(value, low);
                }
            }
        }
    }
}

/// Bits of the difference `step` between two scale factors.
pub fn scale_bits(step: i32) -> u32 {
    SCALEFACTOR[scale_index(step)] & 0xFF
}

/// Write the difference `step` between two scale factors.
pub fn write_scale(bits: &mut Bits, step: i32) {
    bits.code(SCALEFACTOR[scale_index(step)]);
}

fn scale_index(step: i32) -> usize {
    debug_assert!(step.abs() <= 60, "a step of {step} has no code");
    usize::try_from(step + 60).unwrap_or(0).min(120)
}

/// The cheapest codebook of each band of one group, given the bits of each,
/// and what the sections and the lines take together. `length_bits` is 5
/// for a long window, 3 for short ones.
pub fn sections(costs: &[[Option<u32>; BOOKS]], length_bits: u32) -> (Vec<u8>, u32) {
    // The cost of the bands so far when the last is in a given codebook, and
    // whether that codebook goes on from the band before. A section too
    // long for one length takes another; that is only counted at the end.
    let header = 4 + length_bits;
    let mut best = [Some(0); BOOKS];
    let mut from = Vec::with_capacity(costs.len());
    let mut start = 0;
    let mut previous = 0;
    for band in costs {
        let mut next = [None; BOOKS];
        let mut origin = [0_u8; BOOKS];
        for (number, cost) in band.iter().enumerate() {
            let Some(cost) = cost else { continue };
            let opened = start + header;
            let (total, comes_from) = match best[number] {
                Some(going_on) if !from.is_empty() && going_on < opened => (going_on, number),
                _ => (opened, previous),
            };
            next[number] = Some(total + cost);
            origin[number] = u8::try_from(comes_from).unwrap_or(0);
        }
        from.push(origin);
        best = next;
        (start, previous) = cheapest(&best);
    }
    let mut books = vec![0; costs.len()];
    let mut number = previous;
    for (book, origin) in books.iter_mut().zip(&from).rev() {
        *book = u8::try_from(number).unwrap_or(0);
        number = usize::from(origin[number]);
    }
    let lines: u32 = books
        .iter()
        .zip(costs)
        .filter_map(|(&book, costs)| costs[usize::from(book)])
        .sum();
    let sections: u32 = runs(&books)
        .map(|(_, length)| 4 + length_bits * (length / escape(length_bits) + 1))
        .sum();
    (books, lines + sections)
}

fn cheapest(best: &[Option<u32>; BOOKS]) -> (u32, usize) {
    best.iter()
        .enumerate()
        .filter_map(|(number, cost)| Some(((*cost)?, number)))
        .min()
        .unwrap_or((0, 0))
}

/// The length that says another follows.
const fn escape(length_bits: u32) -> u32 {
    (1 << length_bits) - 1
}

/// Neighbouring bands in the same codebook: the codebook and how many.
fn runs(books: &[u8]) -> impl Iterator<Item = (u8, u32)> + '_ {
    books
        .chunk_by(|a, b| a == b)
        .map(|run| (run[0], u32::try_from(run.len()).unwrap_or(0)))
}

/// Write the sections of one group.
pub fn write_sections(bits: &mut Bits, books: &[u8], length_bits: u32) {
    for (book, mut length) in runs(books) {
        bits.put(u32::from(book), 4);
        let escape = escape(length_bits);
        while length >= escape {
            bits.put(escape, length_bits);
            length -= escape;
        }
        bits.put(length, length_bits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(number: usize, lines: &[i32]) -> usize {
        let mut bits = Bits::default();
        write_lines(&mut bits, number, lines);
        bits.count()
    }

    #[test]
    fn the_costs_are_what_is_written() {
        for lines in [
            [0, 0, 0, 0, 0, 0, 0, 0],
            [1, -1, 0, 0, 1, 0, 0, -1],
            [2, -1, 0, 0, 1, 0, 0, -2],
            [4, -3, 0, 0, 1, 0, 0, -4],
            [7, -12, 3, 0, 1, 0, 0, -4],
            [15, -16, 31, 32, -8191, 0, 100, 1],
        ] {
            for (number, cost) in costs(&lines).into_iter().enumerate() {
                if let Some(cost) = cost {
                    assert_eq!(written(number, &lines), cost as usize, "{number} {lines:?}");
                }
            }
        }
    }

    #[test]
    fn the_sections_chosen_are_the_cheapest() {
        // Going on in codebook 5 is cheaper than one section for each.
        let mut first = [None; BOOKS];
        first[3] = Some(10);
        first[5] = Some(12);
        let mut second = [None; BOOKS];
        second[5] = Some(20);
        second[7] = Some(18);
        let (books, bits) = sections(&[first, second], 5);
        assert_eq!((books, bits), (vec![5, 5], 41));
        // Codebooks far enough apart are worth another section.
        first[5] = Some(40);
        let (books, bits) = sections(&[first, second], 5);
        assert_eq!((books, bits), (vec![3, 7], 46));
    }

    #[test]
    fn a_long_section_is_counted_and_written_alike() {
        for (length_bits, bands) in [(5, 30), (5, 31), (5, 49), (3, 7), (3, 14)] {
            let mut cost = [None; BOOKS];
            cost[2] = Some(0);
            let (books, counted) = sections(&vec![cost; bands], length_bits);
            let mut bits = Bits::default();
            write_sections(&mut bits, &books, length_bits);
            assert_eq!(bits.count(), counted as usize);
        }
    }
}
