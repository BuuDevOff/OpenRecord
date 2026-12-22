//! CPU reference of the layer compositor (ADR-0017).
//!
//! It computes, in `f32` and in the same order, what the GPU layer shader
//! (`crates/gpu/src/d3d11/shaders/layer.hlsl`) and the fixed-function blend
//! compute, then quantizes and converts with the CPU converter's integer
//! arithmetic. It is the reference the GPU compositor is tested against,
//! and a fallback for scenes when no GPU is available. It is not fast.
//!
//! The canvas holds premultiplied color: R'G'B' in 0..255 times alpha, and
//! alpha in 0..1. A layer pixel is premultiplied too, and blended as
//! `dst = src + dst · (1 − src.alpha)`.

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, LayerFilter, SceneComposer,
};
use openrecord_media_core::{PixelFormat, Timestamp, VideoFrame};

use crate::blend::{blend, check_blends, LayerBlend};
use crate::cpu::{canvas_coefficients, rgb_to_yuv420, Coefficients, Placement};
use crate::sampling::{bicubic, nearest};
use crate::scene::{layer_geometry, Filter, LayerGeometry, Scene};
use crate::transition::{mix, MixParams, TransitionKind};

/// The `f32` nearest to 1 / 255; the layer shader uses the same bits.
pub(crate) const ALPHA_SCALE: f32 = 1.0 / 255.0;

/// A BGRA or RGBA CPU frame, checked to fit its buffer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RgbaImage<'a> {
    pub data: &'a [u8],
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

impl<'a> RgbaImage<'a> {
    /// The pixels of `frame`, a CPU frame in BGRA8 or RGBA8.
    pub fn of(frame: &'a VideoFrame) -> Result<Self, CompositorError> {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            return Err(CompositorError::Unsupported(
                "a CPU frame is needed here".into(),
            ));
        };
        if !matches!(format, PixelFormat::Bgra8 | PixelFormat::Rgba8) {
            return Err(CompositorError::Unsupported(format!(
                "sources must be BGRA or RGBA, not {format:?}"
            )));
        }
        let (w, h, s) = (*width as usize, *height as usize, *stride as usize);
        if w == 0 || h == 0 || s < w * 4 || data.len() < s * (h - 1) + w * 4 {
            return Err(CompositorError::InvalidFrame(format!(
                "{w}x{h} {format:?} with stride {s} does not fit {} bytes",
                data.len()
            )));
        }
        Ok(Self {
            data,
            format: *format,
            width: *width,
            height: *height,
            stride: *stride,
        })
    }

    /// The texel at `(x, y)`, premultiplied: as `texel()` in layer.hlsl.
    pub(crate) fn texel(&self, x: i32, y: i32) -> [f32; 4] {
        let (red, blue) = if self.format == PixelFormat::Bgra8 {
            (2, 0)
        } else {
            (0, 2)
        };
        // Callers clamp coordinates to the crop, which lies in the image.
        let offset = usize::try_from(y).unwrap_or(0) * self.stride as usize
            + usize::try_from(x).unwrap_or(0) * 4;
        let pixel = &self.data[offset..offset + 4];
        let alpha = f32::from(pixel[3]) * ALPHA_SCALE;
        [
            f32::from(pixel[red]) * alpha,
            f32::from(pixel[1]) * alpha,
            f32::from(pixel[blue]) * alpha,
            alpha,
        ]
    }
}

/// Scene compositor running on the CPU: the reference for
/// [`D3d11Compositor`](crate::D3d11Compositor) scenes.
#[derive(Debug)]
pub struct CpuSceneCompositor {
    canvas: CanvasFormat,
    coefficients: Coefficients,
}

impl SceneComposer for CpuSceneCompositor {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        Self::compose(self, scene, sources, pts)
    }
}

impl CpuSceneCompositor {
    /// A compositor for `canvas` (I420 or NV12, even size, limited or full
    /// range, BT.709 or BT.601), or the reason it cannot render it.
    pub fn new(canvas: CanvasFormat) -> Result<Self, CompositorError> {
        let coefficients = canvas_coefficients(&canvas, "the CPU scene compositor")?;
        Ok(Self {
            canvas,
            coefficients,
        })
    }

    /// The canvas this compositor renders.
    #[must_use]
    pub fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    /// Render `scene`, whose layers name `sources` (CPU BGRA8 or RGBA8
    /// frames) by index, into a frame of the canvas format stamped `pts`.
    pub fn compose(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let rgb = self.compose_rgb(scene, sources)?;
        Ok(self.to_frame(&rgb, pts))
    }

    /// The canvas of `scene` before the conversion to Y'CbCr: quantized
    /// R'G'B', row by row.
    pub fn compose_rgb(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
    ) -> Result<Vec<[u8; 3]>, CompositorError> {
        let images = images(sources)?;
        let canvas = self.canvas_of(scene, &images)?;
        Ok(canvas.iter().map(|pixel| quantize(*pixel)).collect())
    }

    /// [`compose`](Self::compose) with every layer's source passed through
    /// its chain of `filters` first, one chain per layer of `scene` in
    /// order, or none at all (ADR-0127). Image masks name their image
    /// among `sources`. See [`crate::filters::filter_scene`].
    pub fn compose_filtered(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let rgb = self.compose_filtered_rgb(scene, filters, sources)?;
        Ok(self.to_frame(&rgb, pts))
    }

    /// The canvas of [`compose_filtered`](Self::compose_filtered) before
    /// the conversion to Y'CbCr: quantized R'G'B', row by row.
    pub fn compose_filtered_rgb(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<Vec<[u8; 3]>, CompositorError> {
        let (scene, sources) = crate::filters::filter_scene(scene, filters, sources)?;
        self.compose_rgb(&scene, &sources)
    }

    /// [`compose`](Self::compose) with the blend mode of every layer given
    /// in `blends`, one per layer of `scene` in order; empty `blends` keeps
    /// each layer's own (ADR-0103), which the port's `BlendMode` carries.
    pub fn compose_blended(
        &self,
        scene: &Scene,
        blends: &[LayerBlend],
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let rgb = self.compose_blended_rgb(scene, blends, sources)?;
        Ok(self.to_frame(&rgb, pts))
    }

    /// The canvas of [`compose_blended`](Self::compose_blended) before
    /// the conversion to Y'CbCr: quantized R'G'B', row by row.
    pub fn compose_blended_rgb(
        &self,
        scene: &Scene,
        blends: &[LayerBlend],
        sources: &[VideoFrame],
    ) -> Result<Vec<[u8; 3]>, CompositorError> {
        let images = images(sources)?;
        let canvas = self.canvas_blended(scene, blends, &images)?;
        Ok(canvas.iter().map(|pixel| quantize(*pixel)).collect())
    }

    /// Render the frame of a transition of `kind` at `progress` (0 to 1,
    /// from [`Transition::progress`](crate::Transition::progress)) from
    /// the scene `from` to the scene `to`, whose layers both name
    /// `sources` by index, stamped `pts`.
    ///
    /// Both scenes are drawn and mixed before the quantization to 8 bits,
    /// so progress 0 gives exactly [`compose`](Self::compose) of `from`
    /// and progress 1 exactly that of `to`. Where the incoming weight is
    /// the same everywhere and 0 or 1, the other scene is not drawn.
    pub fn compose_transition(
        &self,
        kind: TransitionKind,
        progress: f32,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let rgb = self.compose_transition_rgb(kind, progress, from, to, sources)?;
        Ok(self.to_frame(&rgb, pts))
    }

    /// The canvas of [`compose_transition`](Self::compose_transition)
    /// before the conversion to Y'CbCr: quantized R'G'B', row by row.
    pub fn compose_transition_rgb(
        &self,
        kind: TransitionKind,
        progress: f32,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
    ) -> Result<Vec<[u8; 3]>, CompositorError> {
        let mix_params = MixParams::new(kind, progress, (self.canvas.width, self.canvas.height))?;
        let images = images(sources)?;
        let canvas = match mix_params.uniform() {
            Some(0.0) => self.canvas_of(from, &images)?,
            Some(1.0) => self.canvas_of(to, &images)?,
            _ => {
                let mut outgoing = self.canvas_of(from, &images)?;
                let incoming = self.canvas_of(to, &images)?;
                let width = self.canvas.width as usize;
                for (index, (a, b)) in outgoing.iter_mut().zip(&incoming).enumerate() {
                    let position = [
                        pixel_center(to_u32(index % width)),
                        pixel_center(to_u32(index / width)),
                    ];
                    *a = mix(*a, *b, mix_params.weight(position));
                }
                outgoing
            }
        };
        Ok(canvas.iter().map(|pixel| quantize(*pixel)).collect())
    }

    /// `rgb`, a whole canvas, converted to the canvas format.
    fn to_frame(&self, rgb: &[[u8; 3]], pts: Timestamp) -> VideoFrame {
        let placement = Placement {
            x: 0,
            y: 0,
            width: self.canvas.width as usize,
            height: self.canvas.height as usize,
        };
        let out = rgb_to_yuv420(rgb, placement, &self.canvas, &self.coefficients);
        VideoFrame::Cpu {
            format: self.canvas.pixel_format,
            width: self.canvas.width,
            height: self.canvas.height,
            stride: self.canvas.width,
            data: Arc::from(out.into_boxed_slice()),
            color_space: self.canvas.color_space,
            pts,
        }
    }

    /// The premultiplied `f32` canvas of `scene` over `images`.
    fn canvas_of(
        &self,
        scene: &Scene,
        images: &[RgbaImage<'_>],
    ) -> Result<Vec<[f32; 4]>, CompositorError> {
        self.canvas_blended(scene, &[], images)
    }

    /// [`canvas_of`](Self::canvas_of) with the blend modes of
    /// [`compose_blended`](Self::compose_blended).
    fn canvas_blended(
        &self,
        scene: &Scene,
        blends: &[LayerBlend],
        images: &[RgbaImage<'_>],
    ) -> Result<Vec<[f32; 4]>, CompositorError> {
        check_blends(blends, scene.layers.len())?;
        let canvas_size = (self.canvas.width, self.canvas.height);
        let mut layers = Vec::with_capacity(scene.layers.len());
        for (index, layer) in scene.layers.iter().enumerate() {
            let image = images.get(layer.source).ok_or_else(|| {
                CompositorError::Unsupported(format!(
                    "layer {index}: source {} of {}",
                    layer.source,
                    images.len()
                ))
            })?;
            let mut geometry =
                layer_geometry(index, layer, (image.width, image.height), canvas_size)?;
            if let Some(mode) = blends.get(index) {
                geometry.blend = *mode;
            }
            // Off the canvas: nothing to draw (the GPU skips it too).
            if !geometry.is_empty() {
                layers.push((geometry, image));
            }
        }

        let width = self.canvas.width as usize;
        let background = scene.background.map(f32::from);
        let mut canvas = vec![
            [background[0], background[1], background[2], 1.0];
            width * self.canvas.height as usize
        ];
        for (geometry, image) in &layers {
            draw_layer(&mut canvas, width, geometry, image);
        }
        Ok(canvas)
    }
}

/// The pixels of `sources`, checked.
fn images(sources: &[VideoFrame]) -> Result<Vec<RgbaImage<'_>>, CompositorError> {
    sources.iter().map(RgbaImage::of).collect()
}

/// A pixel index of a canvas, which is far below 2^32 pixels wide.
fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Draw one layer onto `canvas` (`width` pixels per row): `main()` of
/// layer.hlsl for every pixel of the layer's bounds, then the blend of
/// its mode.
fn draw_layer(canvas: &mut [[f32; 4]], width: usize, g: &LayerGeometry, image: &RgbaImage<'_>) {
    let [x0, y0, x1, y1] = g.bounds;
    for py in y0..y1 {
        for px in x0..x1 {
            let Some([lx, ly]) = g.local([pixel_center(px), pixel_center(py)]) else {
                continue;
            };
            let color = match g.filter {
                Filter::Area => area(g, image, lx, ly),
                Filter::Bilinear => bilinear(g, image, lx, ly),
                Filter::Nearest => nearest(g, image, lx, ly),
                Filter::Bicubic => bicubic(g, image, lx, ly),
            };
            let source = color.map(|value| value * g.opacity);
            blend(
                g.blend,
                source,
                &mut canvas[py as usize * width + px as usize],
            );
        }
    }
}

/// `area()` of layer.hlsl.
pub(crate) fn area(g: &LayerGeometry, image: &RgbaImage<'_>, lx: f32, ly: f32) -> [f32; 4] {
    let [left, top, right, bottom] = g.crop.map(as_f32);
    // Either way round: a mirrored layer reads the source right to left.
    let ua = g.crop_origin[0] + (lx - 0.5) * g.to_source[0];
    let ub = g.crop_origin[0] + (lx + 0.5) * g.to_source[0];
    let u0 = ua.min(ub).max(left);
    let u1 = ua.max(ub).min(right);
    let v0 = (g.crop_origin[1] + (ly - 0.5) * g.to_source[1]).max(top);
    let v1 = (g.crop_origin[1] + (ly + 0.5) * g.to_source[1]).min(bottom);
    let x_start = to_i32(u0.floor());
    let x_end = to_i32(u1.ceil());
    let y_end = to_i32(v1.ceil());
    let mut sum = [0.0_f32; 4];
    let mut weight = 0.0_f32;
    for y in to_i32(v0.floor())..y_end {
        let wy = v1.min(as_f32(y + 1)) - v0.max(as_f32(y));
        for x in x_start..x_end {
            let w = (u1.min(as_f32(x + 1)) - u0.max(as_f32(x))) * wy;
            let texel = image.texel(x, y);
            for channel in 0..4 {
                sum[channel] += texel[channel] * w;
            }
            weight += w;
        }
    }
    if weight > 0.0 {
        sum.map(|value| value / weight)
    } else {
        // An enlargement so strong that both ends round to one value.
        nearest(g, image, lx, ly)
    }
}

/// `bilinear()` of layer.hlsl.
fn bilinear(g: &LayerGeometry, image: &RgbaImage<'_>, lx: f32, ly: f32) -> [f32; 4] {
    let sx = g.crop_origin[0] + lx * g.to_source[0] - 0.5;
    let sy = g.crop_origin[1] + ly * g.to_source[1] - 0.5;
    let fx = sx.floor();
    let fy = sy.floor();
    let tx = sx - fx;
    let ty = sy - fy;
    let [left, top, right, bottom] = g.crop;
    let x0 = to_i32(fx).clamp(left, right - 1);
    let x1 = (to_i32(fx) + 1).clamp(left, right - 1);
    let y0 = to_i32(fy).clamp(top, bottom - 1);
    let y1 = (to_i32(fy) + 1).clamp(top, bottom - 1);
    let c00 = image.texel(x0, y0);
    let c10 = image.texel(x1, y0);
    let c01 = image.texel(x0, y1);
    let c11 = image.texel(x1, y1);
    std::array::from_fn(|channel| {
        let top = c00[channel] + (c10[channel] - c00[channel]) * tx;
        let bottom = c01[channel] + (c11[channel] - c01[channel]) * tx;
        top + (bottom - top) * ty
    })
}

/// `floor(clamp(c, 0, 255) + 0.5)` per color channel, as to_nv12.hlsl
/// reads the scene canvas.
fn quantize(pixel: [f32; 4]) -> [u8; 3] {
    std::array::from_fn(|channel| {
        let value = (pixel[channel].clamp(0.0, 255.0) + 0.5).floor();
        // In 0..=255 by the clamp.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = value as u8;
        byte
    })
}

/// The center of pixel `index`, as `SV_Position` reports it.
#[allow(clippy::cast_precision_loss)] // canvas sizes are far below 2^24
fn pixel_center(index: u32) -> f32 {
    index as f32 + 0.5
}

/// `int(value)` of HLSL for the integral values used here.
#[allow(clippy::cast_possible_truncation)]
fn to_i32(value: f32) -> i32 {
    value as i32
}

#[allow(clippy::cast_precision_loss)] // texel coordinates are far below 2^24
fn as_f32(value: i32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::ColorSpace;

    use super::*;
    use crate::scene::{ClipEdge, Crop, Layer, Rect};
    use crate::CpuConverter;
    use openrecord_application::ports::compositor::FrameConverter;

    fn canvas(width: u32, height: u32) -> CanvasFormat {
        CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        }
    }

    /// A BGRA frame filled by `pixel(x, y) -> [r, g, b, a]`.
    fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
        let mut data = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let [r, g, b, a] = pixel(x, y);
                data.extend_from_slice(&[b, g, r, a]);
            }
        }
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 60),
        }
    }

    /// A pattern where every pixel differs from its neighbours.
    fn pattern(x: u32, y: u32) -> [u8; 4] {
        let value = x.wrapping_mul(7) ^ y.wrapping_mul(13);
        let [red, green, blue, _] = value.wrapping_mul(2_654_435_761).to_le_bytes();
        [red, green, blue, 255]
    }

    fn rgb(width: u32, height: u32, scene: &Scene, sources: &[VideoFrame]) -> Vec<[u8; 3]> {
        CpuSceneCompositor::new(canvas(width, height))
            .unwrap()
            .compose_rgb(scene, sources)
            .unwrap()
    }

    fn opaque(pixel: [u8; 4]) -> [u8; 3] {
        [pixel[0], pixel[1], pixel[2]]
    }

    #[test]
    fn a_full_canvas_layer_at_source_size_equals_the_cpu_converter() {
        let source = image(32, 18, pattern);
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 32.0, 18.0))],
        };
        let composed = CpuSceneCompositor::new(canvas(32, 18))
            .unwrap()
            .compose(&scene, std::slice::from_ref(&source), Timestamp::new(5, 60))
            .unwrap();
        let converted = CpuConverter::new(canvas(32, 18))
            .unwrap()
            .convert(&source)
            .unwrap();
        let (VideoFrame::Cpu { data: a, pts, .. }, VideoFrame::Cpu { data: b, .. }) =
            (&composed, &converted)
        else {
            panic!("CPU frames expected");
        };
        assert_eq!(a, b);
        assert_eq!(*pts, Timestamp::new(5, 60));
    }

    #[test]
    fn identity_and_crop_copy_texels() {
        let source = image(16, 8, pattern);
        let mut layer = Layer::new(0, Rect::new(2.0, 1.0, 6.0, 4.0));
        layer.crop = Some(Crop {
            x: 5,
            y: 3,
            width: 6,
            height: 4,
        });
        let scene = Scene {
            background: [10, 20, 30],
            layers: vec![layer],
        };
        let out = rgb(12, 8, &scene, &[source]);
        for y in 0..8 {
            for x in 0..12 {
                let expected = if (2..8).contains(&x) && (1..5).contains(&y) {
                    opaque(pattern(x - 2 + 5, y - 1 + 3))
                } else {
                    [10, 20, 30]
                };
                assert_eq!(out[(y * 12 + x) as usize], expected, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn quarter_and_half_turns_move_texels_exactly() {
        let source = image(4, 2, pattern);
        // 180 degrees: the 4x2 image turned in place.
        let mut layer = Layer::new(0, Rect::new(0.0, 0.0, 4.0, 2.0));
        layer.rotation_degrees = 180.0;
        let out = rgb(
            4,
            2,
            &Scene {
                background: [0; 3],
                layers: vec![layer],
            },
            std::slice::from_ref(&source),
        );
        for y in 0..2 {
            for x in 0..4 {
                assert_eq!(out[(y * 4 + x) as usize], opaque(pattern(3 - x, 1 - y)));
            }
        }
        // 90 degrees clockwise: a 4x2 rect centered at (2, 2) covers 2x4
        // pixels from (1, 0); canvas (cx, cy) shows source (cy, 1 - (cx - 1)).
        layer.rotation_degrees = 90.0;
        layer.rect = Rect::new(0.0, 1.0, 4.0, 2.0);
        let out = rgb(
            4,
            4,
            &Scene {
                background: [0; 3],
                layers: vec![layer],
            },
            &[source],
        );
        for cy in 0..4 {
            for cx in 0..4 {
                let expected = if (1..3).contains(&cx) {
                    opaque(pattern(cy, 2 - cx))
                } else {
                    [0, 0, 0]
                };
                assert_eq!(out[(cy * 4 + cx) as usize], expected, "pixel {cx},{cy}");
            }
        }
    }

    #[test]
    fn a_mirrored_layer_reads_its_crop_right_to_left() {
        let source = image(16, 8, pattern);
        let mut layer = Layer::new(0, Rect::new(2.0, 1.0, 6.0, 4.0));
        layer.crop = Some(Crop {
            x: 5,
            y: 3,
            width: 6,
            height: 4,
        });
        layer.mirrored = true;
        let out = rgb(
            12,
            8,
            &Scene {
                background: [10, 20, 30],
                layers: vec![layer],
            },
            std::slice::from_ref(&source),
        );
        for y in 0..8 {
            for x in 0..12 {
                let expected = if (2..8).contains(&x) && (1..5).contains(&y) {
                    // Column 0 of the layer shows the crop's last column.
                    opaque(pattern(5 + 5 - (x - 2), y - 1 + 3))
                } else {
                    [10, 20, 30]
                };
                assert_eq!(out[(y * 12 + x) as usize], expected, "pixel {x},{y}");
            }
        }
        // Mirrored and turned half a turn: the crop flipped top to bottom.
        layer.rotation_degrees = 180.0;
        let out = rgb(
            12,
            8,
            &Scene {
                background: [10, 20, 30],
                layers: vec![layer],
            },
            &[source],
        );
        for y in 1..5 {
            for x in 2..8 {
                let expected = opaque(pattern(x - 2 + 5, 3 + 3 - (y - 1)));
                assert_eq!(out[(y * 12 + x) as usize], expected, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn a_mirrored_layer_scaled_down_is_the_mirror_of_the_same_layer() {
        // The area filter, at a scale that splits texels across pixels.
        let source = image(30, 12, pattern);
        let plain = Layer::new(0, Rect::new(0.0, 0.0, 11.0, 5.0));
        let mirrored = Layer {
            mirrored: true,
            ..plain
        };
        let draw = |layer: Layer| {
            // An even canvas, as 4:2:0 needs, one pixel wider and taller.
            rgb(
                12,
                6,
                &Scene {
                    background: [0; 3],
                    layers: vec![layer],
                },
                std::slice::from_ref(&source),
            )
        };
        let (plain, mirrored) = (draw(plain), draw(mirrored));
        // The weights are the same areas computed from the other edge: equal
        // up to the rounding of the last bit.
        for y in 0..5 {
            for x in 0..11 {
                let (got, want) = (mirrored[y * 12 + x], plain[y * 12 + (10 - x)]);
                assert!(
                    got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1),
                    "pixel {x},{y}: {got:?} against {want:?}"
                );
            }
        }
    }

    #[test]
    fn a_clipped_layer_is_the_whole_one_inside_its_lines_and_nothing_outside() {
        let source = image(16, 12, pattern);
        let whole = Layer::new(0, Rect::new(0.0, 0.0, 16.0, 12.0));
        let mut cut = whole;
        // Right of 3, and below a diagonal from (3, 2) to (11, 10).
        let across = std::f32::consts::FRAC_1_SQRT_2;
        assert!(cut.clip.push(ClipEdge {
            normal: [1.0, 0.0],
            offset: 3.0,
        }));
        assert!(cut.clip.push(ClipEdge {
            normal: [-across, across],
            offset: -across,
        }));
        let draw = |layer: Layer| {
            rgb(
                16,
                12,
                &Scene {
                    background: [10, 20, 30],
                    layers: vec![layer],
                },
                std::slice::from_ref(&source),
            )
        };
        let (whole, cut) = (draw(whole), draw(cut));
        for y in 0..12_usize {
            for x in 0..16_usize {
                // On the diagonal itself, y = x - 1, rounding decides.
                if y + 1 == x {
                    continue;
                }
                let expected = if x >= 3 && y + 1 > x {
                    whole[y * 16 + x]
                } else {
                    [10, 20, 30]
                };
                assert_eq!(cut[y * 16 + x], expected, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn a_leaning_layer_moves_each_row_by_its_distance_from_the_center() {
        // Four rows of 6 pixels leaning one pixel a row, about y = 4: rows
        // 2 to 5 have their centers 1.5 above to 1.5 below, so they start
        // 1.5 pixels left to 1.5 right. Columns are read halfway between
        // two texels, so the source is even along each row.
        let source = image(6, 4, |_, y| [u8::try_from(y).unwrap() * 60 + 20, 0, 0, 255]);
        let layer = Layer {
            skew: 1.0,
            ..Layer::new(0, Rect::new(4.0, 2.0, 6.0, 4.0))
        };
        let out = rgb(
            16,
            8,
            &Scene {
                background: [0; 3],
                layers: vec![layer],
            },
            &[source],
        );
        for (row, first) in [(2_usize, 3_usize), (3, 4), (4, 5), (5, 6)] {
            let red = u8::try_from(row - 2).unwrap() * 60 + 20;
            for x in 0..16 {
                // The outermost columns lie exactly on the edges.
                if x + 1 == first || x == first + 5 {
                    continue;
                }
                let inside = (first..first + 5).contains(&x);
                let expected = if inside { red } else { 0 };
                assert_eq!(out[row * 16 + x][0], expected, "pixel {x},{row}");
            }
        }
    }

    #[test]
    fn opacity_and_source_alpha_blend_over_the_background() {
        let white = image(2, 2, |_, _| [255, 255, 255, 255]);
        let mut layer = Layer::new(0, Rect::new(0.0, 0.0, 2.0, 2.0));
        layer.opacity = 0.5;
        let scene = Scene {
            background: [0, 100, 200],
            layers: vec![layer],
        };
        // 255·0.5 + background·0.5, rounded half up.
        assert_eq!(rgb(2, 2, &scene, &[white])[0], [128, 178, 228]);

        let half_alpha = image(2, 2, |_, _| [255, 0, 0, 128]);
        layer.opacity = 1.0;
        let scene = Scene {
            background: [0, 0, 255],
            layers: vec![layer],
        };
        // alpha 128/255: 255·a and 255·(1 − a).
        assert_eq!(rgb(2, 2, &scene, &[half_alpha])[0], [128, 0, 127]);
    }

    #[test]
    fn downscaling_averages_and_layers_stack_back_to_front() {
        let checker = image(8, 8, |x, y| {
            if (x + y) % 2 == 0 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        });
        let red = image(2, 2, |_, _| [255, 0, 0, 255]);
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![
                Layer::new(0, Rect::new(0.0, 0.0, 4.0, 4.0)),
                Layer::new(1, Rect::new(2.0, 2.0, 2.0, 2.0)),
            ],
        };
        let out = rgb(4, 4, &scene, &[checker, red]);
        // The checkerboard averages to mid gray; the red layer is on top.
        assert_eq!(out[0], [128, 128, 128]);
        assert_eq!(out[2 * 4 + 2], [255, 0, 0]);
        assert_eq!(out[3 * 4 + 3], [255, 0, 0]);
        assert_eq!(out[4 + 1], [128, 128, 128]);
    }

    #[test]
    fn layers_naming_missing_sources_or_gpu_frames_are_rejected() {
        let scene = Scene {
            background: [0; 3],
            layers: vec![Layer::new(1, Rect::new(0.0, 0.0, 2.0, 2.0))],
        };
        let compositor = CpuSceneCompositor::new(canvas(4, 4)).unwrap();
        let error = compositor
            .compose_rgb(&scene, &[image(2, 2, pattern)])
            .unwrap_err();
        assert!(error.to_string().contains("layer 0"), "{error}");
        assert!(CpuSceneCompositor::new(CanvasFormat {
            pixel_format: PixelFormat::Bgra8,
            ..canvas(4, 4)
        })
        .is_err());
    }
}
