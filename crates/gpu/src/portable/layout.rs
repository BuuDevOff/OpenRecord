//! What the engine and its shaders agree on: where each pass finds its
//! constants, and where the rows of a frame lie in the buffer read back.

use super::engine::OutputFormat;
use super::passes::CONSTANTS_SLOT;
use crate::params::{LayerParams, TransitionMix, MAX_CLIP_LINES};

/// One plane of the rows read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Plane {
    /// Its first word.
    pub(super) start: u32,
    /// Words from one row to the next.
    pub(super) stride: u32,
    /// Bytes of a row, without its padding.
    row: u32,
    pub(super) rows: u32,
}

impl Plane {
    fn new(start: u32, row: u32, rows: u32) -> Self {
        Self {
            start,
            stride: row.div_ceil(4),
            row,
            rows,
        }
    }

    /// The word after its last one.
    pub(super) fn end(self) -> u32 {
        self.start + self.stride * self.rows
    }
}

/// The planes `output` has at `size`, in the order of the frame's bytes.
pub(super) fn planes(output: OutputFormat, (width, height): (u32, u32)) -> Vec<Plane> {
    let luma = Plane::new(0, width, height);
    match output {
        OutputFormat::Bgra => vec![Plane::new(0, width * 4, height)],
        OutputFormat::Nv12(_) => vec![luma, Plane::new(luma.end(), width, height / 2)],
        OutputFormat::I420(_) => {
            let cb = Plane::new(luma.end(), width / 2, height / 2);
            vec![luma, cb, Plane::new(cb.end(), width / 2, height / 2)]
        }
    }
}

/// `words`, the planes as the shaders wrote them, without the padding of
/// their rows; `None` when there is none to leave out.
pub(super) fn without_padding(words: &[u8], planes: &[Plane]) -> Option<Vec<u8>> {
    if planes.iter().all(|plane| plane.stride * 4 == plane.row) {
        return None;
    }
    let mut packed = Vec::with_capacity(words.len());
    for plane in planes {
        let start = plane.start as usize * 4;
        for row in words[start..]
            .chunks(plane.stride as usize * 4)
            .take(plane.rows as usize)
        {
            packed.extend_from_slice(&row[..plane.row as usize]);
        }
    }
    Some(packed)
}

/// The constants of a frame's passes, one slot each, laid out as the
/// uniform structures of the shaders.
#[derive(Default)]
pub(super) struct Constants {
    pub(super) bytes: Vec<u8>,
}

impl Constants {
    /// Start the slot of another pass; returns its offset.
    pub(super) fn slot(&mut self) -> u32 {
        let slot = CONSTANTS_SLOT as usize;
        self.bytes
            .resize(self.bytes.len().next_multiple_of(slot), 0);
        // A scene has far fewer than 2^24 layers.
        u32::try_from(self.bytes.len()).unwrap_or(u32::MAX)
    }

    pub(super) fn floats(&mut self, values: &[f32]) {
        for value in values {
            self.bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }

    pub(super) fn words(&mut self, values: &[u32]) {
        for value in values {
            self.bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }

    fn integers(&mut self, values: &[i32]) {
        for value in values {
            self.bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }

    /// `struct Layer` of layer.wgsl.
    pub(super) fn layer(&mut self, params: &LayerParams, canvas_width: u32) -> u32 {
        let offset = self.slot();
        for pair in [
            params.center,
            params.rotation,
            params.half_size,
            params.size,
            params.to_source,
            params.crop_origin,
        ] {
            self.floats(&pair);
        }
        self.integers(&params.crop);
        self.floats(&[params.opacity]);
        self.words(&[params.filter.shader_value(), params.blend.shader_value()]);
        self.floats(&[params.skew]);
        #[allow(clippy::cast_precision_loss)] // at most MAX_CLIP_LINES
        let mut count = params.clip.count.min(MAX_CLIP_LINES) as f32;
        for [x, y, line] in params.clip.lines {
            self.floats(&[x, y, line, count]);
            count = 0.0;
        }
        self.words(&params.bounds);
        self.words(&[canvas_width]);
        offset
    }

    /// `struct Mix` of mix.wgsl.
    pub(super) fn mix(&mut self, mix: TransitionMix, (width, height): (u32, u32)) -> u32 {
        let offset = self.slot();
        match mix {
            TransitionMix::Uniform(weight) => {
                self.floats(&[weight]);
                self.words(&[0; 7]);
            }
            TransitionMix::Wipe {
                axis,
                reversed,
                extent,
                front,
                inverse_band,
            } => {
                self.words(&[0, 1, axis, u32::from(reversed)]);
                self.floats(&[extent, front, inverse_band, 0.0]);
            }
        }
        self.words(&[width, height, 0, 0]);
        offset
    }

    /// `struct Convert` of convert.wgsl.
    pub(super) fn convert(
        &mut self,
        output: OutputFormat,
        size: (u32, u32),
        planes: &[Plane],
    ) -> u32 {
        let offset = self.slot();
        let (luma, cb, cr) = match output {
            OutputFormat::Nv12(m) | OutputFormat::I420(m) => {
                ([m.luma[0], m.luma[1], m.luma[2], m.luma_offset], m.cb, m.cr)
            }
            OutputFormat::Bgra => ([0; 4], [0; 3], [0; 3]),
        };
        self.integers(&luma);
        self.integers(&[cb[0], cb[1], cb[2], 0, cr[0], cr[1], cr[2], 0]);
        let plane = |index: usize| planes.get(index).copied();
        let start = |index| plane(index).map_or(0, |plane| plane.start);
        let stride = |index| plane(index).map_or(0, |plane| plane.stride);
        self.words(&[size.0, size.1, stride(0), stride(1)]);
        self.words(&[start(1), start(2), 0, 0]);
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{ClipLines, LayerBlend, LayerFilter, YuvMatrix};

    const MATRIX: YuvMatrix = YuvMatrix {
        luma: [1, 2, 3],
        cb: [4, 5, 6],
        cr: [7, 8, 9],
        luma_offset: 16,
    };

    #[test]
    fn rows_whose_length_is_not_a_multiple_of_four_lose_their_padding() {
        // 6 x 4 pixels: luma rows of 6 bytes in 8, chroma of 6 in 8 (NV12)
        // or 3 in 4 (I420).
        for (output, bytes) in [
            (OutputFormat::Nv12(MATRIX), 6 * 4 + 6 * 2),
            (OutputFormat::I420(MATRIX), 6 * 4 + 3 * 2 * 2),
        ] {
            let planes = planes(output, (6, 4));
            let words = planes.last().map_or(0, |plane| plane.end());
            let mut padded = vec![0xEE_u8; words as usize * 4];
            let mut next = 0_u8;
            for plane in &planes {
                for row in 0..plane.rows {
                    let start = (plane.start + row * plane.stride) as usize * 4;
                    for byte in &mut padded[start..start + plane.row as usize] {
                        *byte = next;
                        next += 1;
                    }
                }
            }
            let expected: Vec<u8> = (0..bytes).collect();
            assert_eq!(without_padding(&padded, &planes), Some(expected));
        }
    }

    #[test]
    fn rows_that_fill_their_words_are_taken_as_they_are() {
        for (output, size) in [
            (OutputFormat::Nv12(MATRIX), (8, 4)),
            (OutputFormat::I420(MATRIX), (8, 4)),
            (OutputFormat::Bgra, (5, 3)),
        ] {
            assert_eq!(without_padding(&[0; 64], &planes(output, size)), None);
        }
        // Without padding, the planes follow each other.
        let i420 = planes(OutputFormat::I420(MATRIX), (1920, 1080));
        assert_eq!(i420.last().map(|p| p.end() * 4), Some(1920 * 1080 * 3 / 2));
    }

    #[test]
    fn the_constants_of_a_layer_have_the_layout_of_its_shader() {
        let params = LayerParams {
            center: [1.0, 2.0],
            rotation: [3.0, 4.0],
            half_size: [5.0, 6.0],
            size: [7.0, 8.0],
            to_source: [9.0, 10.0],
            crop_origin: [11.0, 12.0],
            crop: [13, 14, 15, 16],
            opacity: 17.0,
            filter: LayerFilter::Bicubic,
            bounds: [18, 19, 20, 21],
            blend: LayerBlend::Screen,
            skew: 22.0,
            clip: ClipLines {
                lines: [[23.0, 24.0, 25.0]; MAX_CLIP_LINES],
                count: 2,
            },
        };
        let mut constants = Constants::default();
        assert_eq!(constants.layer(&params, 1920), 0);
        // 240 bytes with the padding a uniform structure ends with.
        assert_eq!(constants.bytes.len(), 228);
        assert_eq!(constants.layer(&params, 1920), CONSTANTS_SLOT);
        let float = |at: usize| {
            f32::from_ne_bytes(constants.bytes[at..at + 4].try_into().expect("four bytes"))
        };
        let word = |at: usize| {
            u32::from_ne_bytes(constants.bytes[at..at + 4].try_into().expect("four bytes"))
        };
        assert_eq!(word(32 + 16), 13, "crop");
        assert_eq!([word(68), word(72)], [3, 3], "filter and blend");
        assert!((float(80 + 12) - 2.0).abs() < 1e-6, "count of lines");
        assert!(float(96 + 12).abs() < 1e-6, "in the first line only");
        assert_eq!(word(80 + 16 * MAX_CLIP_LINES), 18, "bounds");
        assert_eq!(word(224), 1920, "canvas width");
    }
}
