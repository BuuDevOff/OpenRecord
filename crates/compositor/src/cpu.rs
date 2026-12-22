//! CPU frame converter: the compositor's bounded fallback (ADR-0011).
//!
//! Scales a BGRA or RGBA frame to fit the canvas with an area-average
//! (box) filter, centers it on black, and converts it to limited- or
//! full-range Y'CbCr 4:2:0 (I420 or NV12) with BT.709 or BT.601
//! coefficients (full range: ADR-0238). Source values are treated as
//! gamma-encoded R'G'B', as video pipelines do.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_media_core::{ColorRange, MatrixCoefficients, PixelFormat, VideoFrame};

/// Integer R'G'B' to Y'CbCr coefficients, scaled by 65536, and the code
/// of black luma: 16 in limited range, 0 in full range (chroma is centred
/// on 128 in both). Each chroma row sums to zero so that grays stay
/// neutral; in full range each luma row sums to 65536 so that white is
/// 255. The GPU compositor runs the same arithmetic with these values.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Coefficients {
    pub(crate) y: [i32; 3],
    pub(crate) cb: [i32; 3],
    pub(crate) cr: [i32; 3],
    pub(crate) luma_offset: i32,
}

/// BT.709 limited range: Kr = 0.2126, Kb = 0.0722, luma scaled by
/// 219/255 and chroma by 224/255.
const BT709: Coefficients = Coefficients {
    y: [11_966, 40_254, 4_064],
    cb: [-6_596, -22_189, 28_785],
    cr: [28_785, -26_145, -2_640],
    luma_offset: 16,
};

/// BT.601 limited range: Kr = 0.299, Kb = 0.114.
const BT601: Coefficients = Coefficients {
    y: [16_829, 33_038, 6_416],
    cb: [-9_714, -19_071, 28_785],
    cr: [28_785, -24_103, -4_682],
    luma_offset: 16,
};

/// BT.709 full range: the same equations without the 219/255 and 224/255
/// scales (ITU-R BT.2100 full-range quantization at 8 bits).
const BT709_FULL: Coefficients = Coefficients {
    y: [13_933, 46_871, 4_732],
    cb: [-7_509, -25_259, 32_768],
    cr: [32_768, -29_763, -3_005],
    luma_offset: 0,
};

/// BT.601 full range.
const BT601_FULL: Coefficients = Coefficients {
    y: [19_595, 38_470, 7_471],
    cb: [-11_058, -21_710, 32_768],
    cr: [32_768, -27_439, -5_329],
    luma_offset: 0,
};

impl Coefficients {
    pub(crate) fn luma(&self, [r, g, b]: [i32; 3]) -> u8 {
        clamp_u8(
            ((self.y[0] * r + self.y[1] * g + self.y[2] * b + 32_768) >> 16) + self.luma_offset,
        )
    }

    pub(crate) fn chroma(&self, [r, g, b]: [i32; 3]) -> (u8, u8) {
        let cb = ((self.cb[0] * r + self.cb[1] * g + self.cb[2] * b + 32_768) >> 16) + 128;
        let cr = ((self.cr[0] * r + self.cr[1] * g + self.cr[2] * b + 32_768) >> 16) + 128;
        (clamp_u8(cb), clamp_u8(cr))
    }
}

fn clamp_u8(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 255)).unwrap_or(u8::MAX)
}

/// Where the scaled image sits on the canvas; all values even.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

fn round_down_even(value: usize) -> usize {
    value & !1
}

/// Fit a `width`x`height` source into the canvas, keeping its aspect ratio.
/// Callers refuse empty frames first; a zero side counts as one pixel here
/// so the ratio never divides by zero.
pub(crate) fn place(
    width: usize,
    height: usize,
    canvas_width: usize,
    canvas_height: usize,
) -> Placement {
    let (width, height) = (width.max(1), height.max(1));
    // Compare width / height ratios without floating point.
    let (fit_width, fit_height) = if width * canvas_height >= height * canvas_width {
        (canvas_width, (height * canvas_width / width).max(2))
    } else {
        ((width * canvas_height / height).max(2), canvas_height)
    };
    let fit_width = round_down_even(fit_width).min(canvas_width);
    let fit_height = round_down_even(fit_height).min(canvas_height);
    Placement {
        x: round_down_even((canvas_width - fit_width) / 2),
        y: round_down_even((canvas_height - fit_height) / 2),
        width: fit_width,
        height: fit_height,
    }
}

/// Source range covered by output index `index` of `out_len`, at least one
/// source pixel wide.
fn source_span(index: usize, out_len: usize, src_len: usize) -> (usize, usize) {
    let start = index * src_len / out_len;
    let end = ((index + 1) * src_len / out_len)
        .max(start + 1)
        .min(src_len);
    (start, end)
}

/// The coefficients for `canvas`: an I420 or NV12 canvas of even size,
/// limited or full range, BT.709 or BT.601. `who` names the compositor in
/// errors.
pub(crate) fn canvas_coefficients(
    canvas: &CanvasFormat,
    who: &str,
) -> Result<Coefficients, CompositorError> {
    if !matches!(canvas.pixel_format, PixelFormat::I420 | PixelFormat::Nv12) {
        return Err(CompositorError::Unsupported(format!(
            "{who} renders I420 or NV12, not {:?}",
            canvas.pixel_format
        )));
    }
    if canvas.width < 2
        || canvas.height < 2
        || !canvas.width.is_multiple_of(2)
        || !canvas.height.is_multiple_of(2)
    {
        return Err(CompositorError::Unsupported(
            "a 4:2:0 canvas needs an even width and height of at least 2".into(),
        ));
    }
    let full = canvas.color_space.range == ColorRange::Full;
    match (canvas.color_space.matrix, full) {
        (MatrixCoefficients::Bt709, false) => Ok(BT709),
        (MatrixCoefficients::Bt709, true) => Ok(BT709_FULL),
        (MatrixCoefficients::Bt601, false) => Ok(BT601),
        (MatrixCoefficients::Bt601, true) => Ok(BT601_FULL),
        (other, _) => Err(CompositorError::Unsupported(format!(
            "{who} has no {other:?} matrix"
        ))),
    }
}

/// Convert `rgb`, a `placement.width` × `placement.height` R'G'B' image
/// placed at `placement` on an otherwise black canvas, to limited- or
/// full-range 4:2:0 in the canvas's pixel format (I420 or NV12): luma per pixel,
/// chroma from the rounded average of each 2x2 block.
pub(crate) fn rgb_to_yuv420(
    rgb: &[[u8; 3]],
    placement: Placement,
    canvas: &CanvasFormat,
    coefficients: &Coefficients,
) -> Vec<u8> {
    let (canvas_width, canvas_height) = (canvas.width as usize, canvas.height as usize);
    // Canvas starts black: Y = 16 in limited range, 0 in full range;
    // Cb = Cr = 128.
    let luma_len = canvas_width * canvas_height;
    let mut out = vec![coefficients.luma([0, 0, 0]); luma_len + luma_len / 2];
    out[luma_len..].fill(128);
    let (luma, chroma) = out.split_at_mut(luma_len);

    for y in 0..placement.height {
        let row = &rgb[y * placement.width..(y + 1) * placement.width];
        let target = (placement.y + y) * canvas_width + placement.x;
        for (x, pixel) in row.iter().enumerate() {
            luma[target + x] = coefficients.luma(pixel.map(i32::from));
        }
    }

    let chroma_width = canvas_width / 2;
    let chroma_plane = chroma_width * (canvas_height / 2);
    for cy in 0..placement.height / 2 {
        for cx in 0..placement.width / 2 {
            let mut sum = [0_i32; 3];
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let pixel = rgb[(cy * 2 + dy) * placement.width + cx * 2 + dx];
                for channel in 0..3 {
                    sum[channel] += i32::from(pixel[channel]);
                }
            }
            let (cb, cr) = coefficients.chroma(sum.map(|channel| (channel + 2) / 4));
            let index = (placement.y / 2 + cy) * chroma_width + placement.x / 2 + cx;
            if canvas.pixel_format == PixelFormat::I420 {
                chroma[index] = cb;
                chroma[chroma_plane + index] = cr;
            } else {
                chroma[index * 2] = cb;
                chroma[index * 2 + 1] = cr;
            }
        }
    }
    out
}

/// [`FrameConverter`] running on the CPU.
#[derive(Debug)]
pub struct CpuConverter {
    canvas: CanvasFormat,
    coefficients: Coefficients,
    /// Scaled R'G'B' of the last frame, reused between frames.
    scratch: Vec<[u8; 3]>,
}

impl CpuConverter {
    /// A converter for `canvas`, or the reason it cannot be rendered.
    pub fn new(canvas: CanvasFormat) -> Result<Self, CompositorError> {
        let coefficients = canvas_coefficients(&canvas, "the CPU converter")?;
        Ok(Self {
            canvas,
            coefficients,
            scratch: Vec::new(),
        })
    }

    /// Scale the source into `self.scratch` with an area-average filter.
    fn scale(
        &mut self,
        source: &[u8],
        stride: usize,
        (width, height): (usize, usize),
        bgra: bool,
        placement: Placement,
    ) {
        let (red, blue) = if bgra { (2, 0) } else { (0, 2) };
        self.scratch.clear();
        self.scratch
            .resize(placement.width * placement.height, [0, 0, 0]);
        let columns: Vec<(usize, usize)> = (0..placement.width)
            .map(|x| source_span(x, placement.width, width))
            .collect();
        for out_y in 0..placement.height {
            let (y0, y1) = source_span(out_y, placement.height, height);
            for (out_x, &(x0, x1)) in columns.iter().enumerate() {
                let mut sum = [0_u32; 3];
                for row in source[y0 * stride..].chunks(stride).take(y1 - y0) {
                    for pixel in row[x0 * 4..x1 * 4].as_chunks::<4>().0 {
                        sum[0] += u32::from(pixel[red]);
                        sum[1] += u32::from(pixel[1]);
                        sum[2] += u32::from(pixel[blue]);
                    }
                }
                let count = u32::try_from((x1 - x0) * (y1 - y0)).unwrap_or(1);
                self.scratch[out_y * placement.width + out_x] = sum
                    .map(|channel| u8::try_from((channel + count / 2) / count).unwrap_or(u8::MAX));
            }
        }
    }
}

impl FrameConverter for CpuConverter {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            pts,
            ..
        } = frame
        else {
            return Err(CompositorError::Unsupported(
                "the CPU converter needs CPU frames".into(),
            ));
        };
        let bgra = match format {
            PixelFormat::Bgra8 => true,
            PixelFormat::Rgba8 => false,
            other => {
                return Err(CompositorError::Unsupported(format!(
                    "the CPU converter reads BGRA or RGBA, not {other:?}"
                )))
            }
        };
        let (width, height, stride) = (*width as usize, *height as usize, *stride as usize);
        if width == 0
            || height == 0
            || stride < width * 4
            || data.len() < stride * (height - 1) + width * 4
        {
            return Err(CompositorError::InvalidFrame(format!(
                "{width}x{height} {format:?} with stride {stride} does not fit {} bytes",
                data.len()
            )));
        }

        let (canvas_width, canvas_height) =
            (self.canvas.width as usize, self.canvas.height as usize);
        let placement = place(width, height, canvas_width, canvas_height);
        self.scale(data, stride, (width, height), bgra, placement);
        let out = rgb_to_yuv420(&self.scratch, placement, &self.canvas, &self.coefficients);

        Ok(VideoFrame::Cpu {
            format: self.canvas.pixel_format,
            width: self.canvas.width,
            height: self.canvas.height,
            stride: self.canvas.width,
            data: Arc::from(out.into_boxed_slice()),
            color_space: self.canvas.color_space,
            pts: *pts,
        })
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, Timestamp};

    use super::*;

    fn canvas(width: u32, height: u32, format: PixelFormat) -> CanvasFormat {
        CanvasFormat {
            width,
            height,
            pixel_format: format,
            color_space: ColorSpace::BT709_SDR,
        }
    }

    /// A BGRA frame filled by `pixel(x, y) -> [b, g, r]`.
    fn bgra(width: u32, height: u32, pixel: impl Fn(usize, usize) -> [u8; 3]) -> VideoFrame {
        let mut data = Vec::new();
        for y in 0..height as usize {
            for x in 0..width as usize {
                let [b, g, r] = pixel(x, y);
                data.extend_from_slice(&[b, g, r, 255]);
            }
        }
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(42, 60),
        }
    }

    fn planes(frame: &VideoFrame) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            data,
            ..
        } = frame
        else {
            panic!("CPU frame expected");
        };
        let luma = (*width * *height) as usize;
        let (y, chroma) = data.split_at(luma);
        if *format == PixelFormat::I420 {
            let (u, v) = chroma.split_at(luma / 4);
            (y.to_vec(), u.to_vec(), v.to_vec())
        } else {
            let u = chroma.iter().step_by(2).copied().collect();
            let v = chroma.iter().skip(1).step_by(2).copied().collect();
            (y.to_vec(), u, v)
        }
    }

    #[test]
    fn primaries_convert_to_the_bt709_limited_range_values() {
        // Expected values from the BT.709 equations, rounded.
        for ([b, g, r], (y, u, v)) in [
            ([255, 255, 255], (235, 128, 128)),
            ([0, 0, 0], (16, 128, 128)),
            ([0, 0, 255], (63, 102, 240)),
            ([0, 255, 0], (173, 42, 26)),
            ([255, 0, 0], (32, 240, 118)),
        ] {
            let mut converter = CpuConverter::new(canvas(4, 4, PixelFormat::I420)).unwrap();
            let out = converter.convert(&bgra(4, 4, |_, _| [b, g, r])).unwrap();
            let (luma, cb, cr) = planes(&out);
            assert!(
                luma.iter().all(|&value| value == y),
                "Y for {r},{g},{b}: {luma:?}"
            );
            assert!(
                cb.iter().all(|&value| value == u),
                "Cb for {r},{g},{b}: {cb:?}"
            );
            assert!(
                cr.iter().all(|&value| value == v),
                "Cr for {r},{g},{b}: {cr:?}"
            );
        }
    }

    #[test]
    fn full_range_uses_every_code_for_both_matrices() {
        // Expected values from the BT.709 and BT.601 equations at full
        // range: Y = 255 · Y', C = 128 + 255 · C', rounded and clamped
        // (blue's Cb, 255.5, clamps to 255).
        for (matrix, cases) in [
            (
                MatrixCoefficients::Bt709,
                [
                    ([255, 255, 255], (255, 128, 128)),
                    ([0, 0, 0], (0, 128, 128)),
                    ([0, 0, 255], (54, 99, 255)),
                    ([0, 255, 0], (182, 30, 12)),
                    ([255, 0, 0], (18, 255, 116)),
                    ([128, 128, 128], (128, 128, 128)),
                ],
            ),
            (
                MatrixCoefficients::Bt601,
                [
                    ([255, 255, 255], (255, 128, 128)),
                    ([0, 0, 0], (0, 128, 128)),
                    ([0, 0, 255], (76, 85, 255)),
                    ([0, 255, 0], (150, 44, 21)),
                    ([255, 0, 0], (29, 255, 107)),
                    ([128, 128, 128], (128, 128, 128)),
                ],
            ),
        ] {
            let mut format = canvas(2, 2, PixelFormat::Nv12);
            format.color_space.matrix = matrix;
            format.color_space.range = ColorRange::Full;
            let mut converter = CpuConverter::new(format).unwrap();
            for ([b, g, r], expected) in cases {
                let out = converter.convert(&bgra(2, 2, |_, _| [b, g, r])).unwrap();
                let VideoFrame::Cpu { color_space, .. } = &out else {
                    panic!("CPU frame expected");
                };
                assert_eq!(color_space.range, ColorRange::Full);
                let (luma, cb, cr) = planes(&out);
                assert_eq!((luma[0], cb[0], cr[0]), expected, "{matrix:?} {r},{g},{b}");
            }
        }
    }

    #[test]
    fn full_range_bars_are_black_at_code_zero() {
        let mut format = canvas(32, 18, PixelFormat::I420);
        format.color_space.range = ColorRange::Full;
        let out = CpuConverter::new(format)
            .unwrap()
            .convert(&bgra(24, 18, |_, _| [255, 255, 255]))
            .unwrap();
        let (luma, cb, _) = planes(&out);
        assert_eq!(&luma[..4], &[0; 4]);
        assert!(luma[4..28].iter().all(|&value| value == 255));
        assert_eq!(cb[0], 128);
    }

    #[test]
    fn bt601_uses_its_own_coefficients() {
        let mut bt601 = canvas(2, 2, PixelFormat::I420);
        bt601.color_space.matrix = MatrixCoefficients::Bt601;
        let mut converter = CpuConverter::new(bt601).unwrap();
        // Red: Y = 16 + 219 * 0.299, Cb = 128 - 224 * 0.169, Cr = 240.
        let (luma, cb, cr) = planes(&converter.convert(&bgra(2, 2, |_, _| [0, 0, 255])).unwrap());
        assert_eq!((luma[0], cb[0], cr[0]), (81, 90, 240));
    }

    #[test]
    fn a_4_3_source_is_pillarboxed_on_a_16_9_canvas() {
        let mut converter = CpuConverter::new(canvas(32, 18, PixelFormat::I420)).unwrap();
        let out = converter
            .convert(&bgra(24, 18, |_, _| [255, 255, 255]))
            .unwrap();
        let (luma, _, _) = planes(&out);
        // 24x18 fits as 24x18, centered: 4 black columns on each side.
        let row: Vec<u8> = luma[..32].to_vec();
        assert_eq!(&row[..4], &[16; 4]);
        assert!(row[4..28].iter().all(|&value| value == 235));
        assert_eq!(&row[28..], &[16; 4]);
    }

    #[test]
    fn downscaling_averages_the_covered_area() {
        let mut converter = CpuConverter::new(canvas(4, 4, PixelFormat::I420)).unwrap();
        // A 1-pixel black and white checkerboard at 8x8 averages to mid gray.
        let out = converter
            .convert(&bgra(8, 8, |x, y| {
                if (x + y) % 2 == 0 {
                    [255, 255, 255]
                } else {
                    [0, 0, 0]
                }
            }))
            .unwrap();
        let (luma, _, _) = planes(&out);
        let mid = CpuConverter::new(canvas(2, 2, PixelFormat::I420))
            .unwrap()
            .coefficients
            .luma([128, 128, 128]);
        assert!(
            luma.iter().all(|&value| value.abs_diff(mid) <= 1),
            "{luma:?}"
        );
    }

    #[test]
    fn nv12_interleaves_chroma_and_keeps_the_timestamp() {
        let mut converter = CpuConverter::new(canvas(4, 2, PixelFormat::Nv12)).unwrap();
        let out = converter.convert(&bgra(4, 2, |_, _| [0, 0, 255])).unwrap();
        assert_eq!(out.pts(), Timestamp::new(42, 60));
        assert_eq!(out.format(), PixelFormat::Nv12);
        let VideoFrame::Cpu { data, .. } = &out else {
            unreachable!()
        };
        assert_eq!(&data[8..], &[102, 240, 102, 240]);
    }

    #[test]
    fn rgba_input_swaps_channels() {
        let mut converter = CpuConverter::new(canvas(2, 2, PixelFormat::I420)).unwrap();
        let mut frame = bgra(2, 2, |_, _| [255, 0, 0]);
        if let VideoFrame::Cpu { format, .. } = &mut frame {
            *format = PixelFormat::Rgba8;
        }
        // Bytes [255, 0, 0] read as RGBA are pure red.
        let (luma, _, _) = planes(&converter.convert(&frame).unwrap());
        assert_eq!(luma, vec![63; 4]);
    }

    #[test]
    fn unsupported_canvases_and_frames_are_rejected() {
        assert!(CpuConverter::new(canvas(3, 2, PixelFormat::I420)).is_err());
        assert!(CpuConverter::new(canvas(4, 4, PixelFormat::Bgra8)).is_err());
        let mut full = canvas(4, 4, PixelFormat::I420);
        full.color_space = ColorSpace::SRGB;
        assert!(CpuConverter::new(full).is_err());

        let mut converter = CpuConverter::new(canvas(4, 4, PixelFormat::I420)).unwrap();
        let mut short = bgra(4, 4, |_, _| [0, 0, 0]);
        if let VideoFrame::Cpu { data, .. } = &mut short {
            *data = Arc::from(vec![0_u8; 10].into_boxed_slice());
        }
        assert!(matches!(
            converter.convert(&short),
            Err(CompositorError::InvalidFrame(_))
        ));
    }

    /// Cost of one 3440x1440 frame, the development machine's primary
    /// display, onto the usual canvases. Run with `--release`.
    #[test]
    #[ignore = "measurement; run with --release -- --ignored --nocapture"]
    fn measure_display_size_conversion() {
        let frame = bgra(3440, 1440, |x, y| {
            [
                u8::try_from(x % 256).unwrap(),
                u8::try_from(y % 256).unwrap(),
                u8::try_from((x + y) % 256).unwrap(),
            ]
        });
        for (width, height) in [(640, 360), (1280, 720), (1920, 1080)] {
            let mut converter =
                CpuConverter::new(canvas(width, height, PixelFormat::I420)).unwrap();
            converter.convert(&frame).unwrap();
            let runs = 20_u32;
            let started = std::time::Instant::now();
            for _ in 0..runs {
                converter.convert(&frame).unwrap();
            }
            println!(
                "3440x1440 BGRA -> {width}x{height} I420: {:?} per frame",
                started.elapsed() / runs
            );
        }
    }

    #[test]
    fn placement_keeps_aspect_and_even_coordinates() {
        assert_eq!(
            place(3440, 1440, 1920, 1080),
            Placement {
                x: 0,
                y: 138,
                width: 1920,
                height: 802
            }
        );
        assert_eq!(
            place(1080, 1920, 1920, 1080),
            Placement {
                x: 656,
                y: 0,
                width: 606,
                height: 1080
            }
        );
    }
}
