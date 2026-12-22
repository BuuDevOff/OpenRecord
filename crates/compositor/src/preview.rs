//! The program preview drawn on the CPU (ADR-0028).
//!
//! It places layers exactly as the scene compositors do (the same
//! [`layer_geometry`]), but samples for speed rather than as the GPU
//! reference: four nearest texels spread over the pixel's footprint when
//! a source is drawn smaller than it is, bilinear otherwise. That keeps a
//! 1440p display drawn into a preview well to four texel reads a pixel,
//! where the reference area filter reads a dozen. The output is opaque
//! BGRA rows, ready for the UI. A filter the item asks for (ADR-0293) is
//! drawn as the scene compositors draw it, but an area average over more
//! than a texel and a half, which stays four texels.
//!
//! Layers are mixed in their own blend mode (ADR-0103) with the formulas
//! of the scene compositors, on this 8-bit canvas: a sum past white is
//! clamped after each layer rather than once at the end, so a Multiply or
//! Screen layer over an Additive overflow reads white where the scene
//! compositors read more. Source filters are not drawn here: the preview
//! renderer port takes a scene without them (ADR-0127).
//!
//! A fade or a wipe (ADR-0195) draws both scenes so, then mixes the two
//! 8-bit canvases with the weights of the compositor's transition
//! ([`MixParams`], ADR-0079), rounding once more. A frame whose weight is
//! 0 or 1 everywhere draws one scene only, byte for byte as `render`.

use openrecord_application::ports::compositor::{
    CompositorError, PreviewTransition, PreviewTransitionRenderer, Scene,
};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_domain::scene::ScaleFilter;
use openrecord_media_core::VideoFrame;

use crate::blend::{blend, LayerBlend};
use crate::cpu_scene::{area, RgbaImage};
use crate::sampling::{bicubic, nearest};
use crate::scene::{layer_geometry, LayerGeometry};
use crate::transition::{mix, MixParams, Transition};

/// Source texels per preview pixel from which four taps replace bilinear.
const SUPERSAMPLE_FROM: f32 = 1.5;
/// Largest preview side.
const MAX_SIDE: u32 = 8_192;

/// The program preview on the CPU.
#[derive(Debug, Default, Clone, Copy)]
pub struct CpuPreviewRenderer;

impl CpuPreviewRenderer {
    /// A renderer.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl PreviewRenderer for CpuPreviewRenderer {
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(CompositorError::Unsupported(format!(
                "a {width}x{height} preview; sides must be 1 to {MAX_SIDE}"
            )));
        }
        let images = sources
            .iter()
            .map(RgbaImage::of)
            .collect::<Result<Vec<_>, _>>()?;
        let [red, green, blue] = scene.background;
        let mut canvas = [blue, green, red, u8::MAX].repeat(width as usize * height as usize);
        for (index, layer) in scene.layers.iter().enumerate() {
            let image = images.get(layer.source).ok_or_else(|| {
                CompositorError::Unsupported(format!(
                    "layer {index}: source {} of {}",
                    layer.source,
                    images.len()
                ))
            })?;
            let geometry =
                layer_geometry(index, layer, (image.width, image.height), (width, height))?;
            if !geometry.is_empty() {
                draw(&mut canvas, width as usize, &geometry, image);
            }
        }
        Ok(canvas)
    }
}

impl PreviewTransitionRenderer for CpuPreviewRenderer {
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        let params = preview_mix(frame)?;
        match params.uniform() {
            Some(weight) if weight <= 0.0 => {
                return self.render(frame.from, sources, width, height)
            }
            Some(weight) if weight >= 1.0 => return self.render(frame.to, sources, width, height),
            _ => {}
        }
        let mut canvas = self.render(frame.from, sources, width, height)?;
        let incoming = self.render(frame.to, sources, width, height)?;
        mix_rows(&mut canvas, &incoming, width, &params);
        Ok(canvas)
    }
}

/// The weights of the incoming scene at each pixel of a preview frame of
/// a transition: its kind as the compositor draws a studio transition,
/// its progress from media time, over the canvas as drawn on the preview.
pub(crate) fn preview_mix(frame: &PreviewTransition<'_>) -> Result<MixParams, CompositorError> {
    let transition = Transition::from(frame.transition);
    let progress = transition.progress(frame.start, frame.now)?;
    MixParams::new(transition.kind, progress, frame.canvas)
}

/// Mix the BGRA rows `incoming` into `canvas`, both `width` pixels a row,
/// by the incoming weight of each pixel. Alpha stays opaque.
fn mix_rows(canvas: &mut [u8], incoming: &[u8], width: u32, params: &MixParams) {
    let row = width as usize * 4;
    for (y, (rows, other)) in canvas
        .chunks_exact_mut(row)
        .zip(incoming.chunks_exact(row))
        .enumerate()
    {
        let y = centre(u32::try_from(y).unwrap_or(u32::MAX));
        let (pixels, _) = rows.as_chunks_mut::<4>();
        let (others, _) = other.as_chunks::<4>();
        for (x, (pixel, other)) in pixels.iter_mut().zip(others).enumerate() {
            let weight = params.weight([centre(u32::try_from(x).unwrap_or(u32::MAX)), y]);
            let a = [pixel[0], pixel[1], pixel[2], u8::MAX].map(f32::from);
            let b = [other[0], other[1], other[2], u8::MAX].map(f32::from);
            let mixed = mix(a, b, weight);
            for channel in 0..3 {
                pixel[channel] = byte(mixed[channel]);
            }
        }
    }
}

/// Draw one layer over `canvas`, `width` pixels a row.
fn draw(canvas: &mut [u8], width: usize, g: &LayerGeometry, image: &RgbaImage<'_>) {
    let supersample =
        g.to_source[0].abs() >= SUPERSAMPLE_FROM || g.to_source[1].abs() >= SUPERSAMPLE_FROM;
    let [x0, y0, x1, y1] = g.bounds;
    for py in y0..y1 {
        let row = py as usize * width;
        for px in x0..x1 {
            let Some([lx, ly]) = g.local([centre(px), centre(py)]) else {
                continue;
            };
            let colour = match g.scale_filter {
                ScaleFilter::Automatic | ScaleFilter::Area if supersample => {
                    four_taps(g, image, lx, ly)
                }
                ScaleFilter::Automatic | ScaleFilter::Bilinear => bilinear(g, image, lx, ly),
                ScaleFilter::Nearest => nearest(g, image, lx, ly),
                ScaleFilter::Bicubic => bicubic(g, image, lx, ly),
                ScaleFilter::Area => area(g, image, lx, ly),
            };
            let alpha = colour[3] * g.opacity;
            if alpha <= 0.0 {
                continue;
            }
            let pixel = &mut canvas[(row + px as usize) * 4..][..4];
            if g.blend == LayerBlend::Normal {
                let keep = 1.0 - alpha;
                // `colour` is premultiplied R, G, B; the canvas is B, G, R.
                for (channel, value) in [(0, colour[2]), (1, colour[1]), (2, colour[0])] {
                    pixel[channel] = byte(value * g.opacity + f32::from(pixel[channel]) * keep);
                }
            } else {
                let mut below = [
                    f32::from(pixel[2]),
                    f32::from(pixel[1]),
                    f32::from(pixel[0]),
                    1.0,
                ];
                blend(g.blend, colour.map(|value| value * g.opacity), &mut below);
                for (channel, value) in [(0, below[2]), (1, below[1]), (2, below[0])] {
                    pixel[channel] = byte(value);
                }
            }
        }
    }
}

/// The mean of the nearest texels to four points spread over the pixel's
/// footprint in the source.
fn four_taps(geometry: &LayerGeometry, image: &RgbaImage<'_>, lx: f32, ly: f32) -> [f32; 4] {
    let g = geometry;
    let mut sum = [0.0_f32; 4];
    for (ox, oy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
        let su = g.crop_origin[0] + (lx + ox) * g.to_source[0];
        let sv = g.crop_origin[1] + (ly + oy) * g.to_source[1];
        let x = texel_index(su).clamp(g.crop[0], g.crop[2] - 1);
        let y = texel_index(sv).clamp(g.crop[1], g.crop[3] - 1);
        let texel = image.texel(x, y);
        for channel in 0..4 {
            sum[channel] += texel[channel];
        }
    }
    sum.map(|value| value * 0.25)
}

/// Bilinear interpolation of the four texels around the pixel's centre.
fn bilinear(g: &LayerGeometry, image: &RgbaImage<'_>, lx: f32, ly: f32) -> [f32; 4] {
    let sx = g.crop_origin[0] + lx * g.to_source[0] - 0.5;
    let sy = g.crop_origin[1] + ly * g.to_source[1] - 0.5;
    let fx = sx.floor();
    let fy = sy.floor();
    let tx = sx - fx;
    let ty = sy - fy;
    let [left, top, right, bottom] = g.crop;
    let x0 = texel_index(fx).clamp(left, right - 1);
    let x1 = (texel_index(fx) + 1).clamp(left, right - 1);
    let y0 = texel_index(fy).clamp(top, bottom - 1);
    let y1 = (texel_index(fy) + 1).clamp(top, bottom - 1);
    let c00 = image.texel(x0, y0);
    let c10 = image.texel(x1, y0);
    let c01 = image.texel(x0, y1);
    let c11 = image.texel(x1, y1);
    std::array::from_fn(|channel| {
        let upper = c00[channel] + (c10[channel] - c00[channel]) * tx;
        let lower = c01[channel] + (c11[channel] - c01[channel]) * tx;
        upper + (lower - upper) * ty
    })
}

/// The centre of pixel `index`.
#[allow(clippy::cast_precision_loss)] // preview sides are far below 2^24
fn centre(index: u32) -> f32 {
    index as f32 + 0.5
}

/// The texel holding coordinate `value`; saturates far outside.
#[allow(clippy::cast_possible_truncation)]
fn texel_index(value: f32) -> i32 {
    value.floor() as i32
}

/// `value` rounded to a byte.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 255.0) + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::compositor::{Crop, Layer, Rect};
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

    use super::*;

    /// A BGRA frame whose pixel `(x, y)` is `paint(x, y)` as R, G, B, A.
    fn frame(width: u32, height: u32, paint: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let [r, g, b, a] = paint(x, y);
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
            pts: Timestamp::from_nanos(0),
        }
    }

    /// Pixel `(x, y)` of a `width`-wide BGRA canvas, as R, G, B, A.
    fn at(canvas: &[u8], width: u32, column: u32, row: u32) -> [u8; 4] {
        let offset = ((row * width + column) * 4) as usize;
        let [blue, green, red, alpha] = canvas[offset..offset + 4] else {
            unreachable!()
        };
        [red, green, blue, alpha]
    }

    fn render(scene: &Scene, sources: &[VideoFrame], width: u32, height: u32) -> Vec<u8> {
        CpuPreviewRenderer::new()
            .render(scene, sources, width, height)
            .unwrap()
    }

    /// Time to draw one 3440 × 1440 display, fitted, at three preview
    /// sizes. Run in release:
    /// `cargo test --release -p openrecord-compositor --lib -- --ignored --nocapture render_time`.
    #[test]
    #[ignore = "timing; run in release with --ignored --nocapture"]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    fn render_time_of_a_fitted_display() {
        let display = frame(3440, 1440, |x, y| {
            [(x % 251) as u8, (y % 241) as u8, 90, 255]
        });
        let renderer = CpuPreviewRenderer::new();
        for (width, height) in [(640_u32, 360_u32), (1280, 720), (1920, 1080)] {
            let drawn = width as f32 * 1440.0 / 3440.0;
            let top = (height as f32 - drawn) / 2.0;
            let scene = Scene {
                background: [0, 0, 0],
                layers: vec![Layer::new(0, Rect::new(0.0, top, width as f32, drawn))],
            };
            renderer
                .render(&scene, std::slice::from_ref(&display), width, height)
                .unwrap();
            let runs = 30;
            let start = std::time::Instant::now();
            for _ in 0..runs {
                renderer
                    .render(&scene, std::slice::from_ref(&display), width, height)
                    .unwrap();
            }
            let each = start.elapsed() / runs;
            println!("3440x1440 display drawn at {width}x{height}: {each:?} per frame");
        }
    }

    #[test]
    fn an_empty_scene_is_the_opaque_background() {
        let scene = Scene {
            background: [10, 20, 30],
            layers: Vec::new(),
        };
        let canvas = render(&scene, &[], 3, 2);
        assert_eq!(canvas.len(), 3 * 2 * 4);
        assert!(canvas
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [30, 20, 10, 255]));
    }

    #[test]
    fn a_large_source_drawn_small_averages_its_footprint() {
        // Stripes two columns wide alternate black and white. Each preview
        // pixel covers four columns, one stripe of each, and its taps sit at
        // a quarter and three quarters of it: one black, one white.
        let source = frame(16, 16, |x, _| {
            if (x / 2) % 2 == 0 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        });
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 4.0, 4.0))],
        };
        let canvas = render(&scene, &[source], 4, 4);
        for (x, y) in [(0, 0), (3, 3), (1, 2)] {
            let [r, g, b, a] = at(&canvas, 4, x, y);
            assert_eq!(a, 255);
            assert!(
                (r, g, b) == (128, 128, 128) || (r, g, b) == (127, 127, 127),
                "{r} {g} {b}"
            );
        }
    }

    #[test]
    fn a_mirrored_layer_is_drawn_right_to_left_at_any_scale() {
        // Four columns of distinct colours.
        let colours: [[u8; 4]; 4] = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let column = |x: u32| colours[usize::try_from(x).unwrap()];
        let mirrored = Layer {
            mirrored: true,
            ..Layer::new(0, Rect::new(0.0, 0.0, 4.0, 2.0))
        };
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![mirrored],
        };
        let canvas = render(&scene, &[frame(4, 2, |x, _| column(x))], 4, 2);
        for x in 0..4 {
            assert_eq!(at(&canvas, 4, x, 1), column(3 - x), "column {x}");
        }
        // The same layer over a source ten times wider, drawn through the
        // supersampled taps: the first pixel holds the last columns.
        let canvas = render(&scene, &[frame(40, 4, |x, _| column(x / 10))], 4, 2);
        for x in 0..4 {
            assert_eq!(at(&canvas, 4, x, 0), column(3 - x), "column {x}, shrunk");
        }
    }

    #[test]
    fn layers_are_placed_cropped_and_blended_over_the_background() {
        // Left half red, right half blue; the crop keeps the right half.
        let source = frame(4, 2, |x, _| {
            if x < 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        let half_green = frame(1, 1, |_, _| [0, 255, 0, 128]);
        let mut cropped = Layer::new(0, Rect::new(2.0, 0.0, 2.0, 2.0));
        cropped.crop = Some(Crop {
            x: 2,
            y: 0,
            width: 2,
            height: 2,
        });
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![cropped, Layer::new(1, Rect::new(0.0, 0.0, 1.0, 1.0))],
        };
        let canvas = render(&scene, &[source, half_green], 4, 2);
        assert_eq!(
            at(&canvas, 4, 3, 1),
            [0, 0, 255, 255],
            "cropped to the blue half"
        );
        assert_eq!(
            at(&canvas, 4, 1, 1),
            [0, 0, 0, 255],
            "background where nothing is"
        );
        assert_eq!(
            at(&canvas, 4, 0, 0),
            [0, 128, 0, 255],
            "half green over black"
        );
    }

    #[test]
    fn layers_are_mixed_in_their_blend_mode_as_the_scene_compositor_mixes_them() {
        use openrecord_application::ports::compositor::{BlendMode, CanvasFormat};

        use crate::CpuSceneCompositor;

        // A ramp under a hash pattern with partial alpha, in each mode; the
        // sums stay below white, so the 8-bit canvas loses only rounding.
        let code = |value: u32| u8::try_from(value).unwrap();
        let base = frame(16, 8, |x, y| [code(x * 8), code(y * 12), 90, 255]);
        let top = frame(16, 8, |x, y| {
            let v = (x * 37 + y * 101) % 120;
            [code(v), code(v * 2 % 120), 60, code(255 - x * 9)]
        });
        let compositor = CpuSceneCompositor::new(CanvasFormat {
            width: 16,
            height: 8,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        })
        .unwrap();
        for mode in [
            BlendMode::Normal,
            BlendMode::Additive,
            BlendMode::Multiply,
            BlendMode::Screen,
        ] {
            let mut layer = Layer::new(1, Rect::new(0.0, 0.0, 16.0, 8.0));
            layer.blend = mode;
            layer.opacity = 0.75;
            let scene = Scene {
                background: [0, 0, 0],
                layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 16.0, 8.0)), layer],
            };
            let sources = [base.clone(), top.clone()];
            let canvas = render(&scene, &sources, 16, 8);
            let reference = compositor.compose_rgb(&scene, &sources).unwrap();
            let plain = render(
                &Scene {
                    layers: vec![scene.layers[0], Layer::new(1, layer.rect)],
                    ..scene.clone()
                },
                &sources,
                16,
                8,
            );
            for y in 0..8 {
                for x in 0..16 {
                    let [r, g, b, a] = at(&canvas, 16, x, y);
                    assert_eq!(a, 255);
                    let expected = reference[(y * 16 + x) as usize];
                    for (got, want) in [r, g, b].into_iter().zip(expected) {
                        assert!(
                            got.abs_diff(want) <= 1,
                            "{mode:?} ({x}, {y}): {got} vs {want}"
                        );
                    }
                }
            }
            if mode != BlendMode::Normal {
                assert_ne!(canvas, plain, "{mode:?} changes the picture");
            }
        }
    }

    #[test]
    fn a_quarter_turn_swaps_the_axes() {
        // A 2 × 1 source, red then blue, drawn 4 × 2 at the middle of a
        // 4 × 4 canvas and turned 90° clockwise about its centre: it stands
        // in columns 1 and 2, red on top and blue at the bottom.
        let source = frame(2, 1, |x, _| {
            if x == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        let mut layer = Layer::new(0, Rect::new(0.0, 1.0, 4.0, 2.0));
        layer.rotation_degrees = 90.0;
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![layer],
        };
        let canvas = render(&scene, &[source], 4, 4);
        for x in [1, 2] {
            assert_eq!(at(&canvas, 4, x, 0), [255, 0, 0, 255], "red on top");
            assert_eq!(at(&canvas, 4, x, 3), [0, 0, 255, 255], "blue below");
        }
        for y in 0..4 {
            assert_eq!(at(&canvas, 4, 0, y), [0, 0, 0, 255], "column 0 is clear");
            assert_eq!(at(&canvas, 4, 3, y), [0, 0, 0, 255], "column 3 is clear");
        }
    }

    #[test]
    fn bad_sizes_and_missing_sources_are_refused() {
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 1.0, 1.0))],
        };
        let renderer = CpuPreviewRenderer::new();
        assert!(renderer.render(&scene, &[], 0, 4).is_err());
        assert!(renderer.render(&scene, &[], 4, 4).is_err());
    }

    /// A scene of one colour over the whole `width` × `height` canvas.
    #[allow(clippy::cast_precision_loss)]
    fn plain(source: usize, width: u32, height: u32) -> Scene {
        Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(
                source,
                Rect::new(0.0, 0.0, width as f32, height as f32),
            )],
        }
    }

    const RED: [u8; 4] = [220, 20, 20, 255];
    const BLUE: [u8; 4] = [20, 20, 220, 255];

    /// One frame, `now_ms` into `transition`, from red to blue on a
    /// `width` × `height` preview whose canvas is `canvas`.
    fn transition_frame(
        transition: openrecord_domain::studio::Transition,
        now_ms: i64,
        (width, height): (u32, u32),
        canvas: (u32, u32),
    ) -> Result<Vec<u8>, CompositorError> {
        let sources = [frame(2, 2, |_, _| RED), frame(2, 2, |_, _| BLUE)];
        let from = plain(0, width, height);
        let to = plain(1, width, height);
        CpuPreviewRenderer::new().render_transition(
            &PreviewTransition {
                from: &from,
                to: &to,
                transition,
                start: Timestamp::new(1_000, 1_000),
                now: Timestamp::new(1_000 + now_ms, 1_000),
                canvas,
            },
            &sources,
            width,
            height,
        )
    }

    fn near(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
    }

    #[test]
    fn a_fade_mixes_the_two_scenes_by_its_progress() {
        use openrecord_domain::studio::Transition;
        let fade = Transition::fade(1_000).unwrap();
        let size = (8, 4);
        let sources = [frame(2, 2, |_, _| RED), frame(2, 2, |_, _| BLUE)];
        // Its ends are each scene drawn alone, byte for byte.
        let first = transition_frame(fade, 0, size, size).unwrap();
        assert_eq!(first, render(&plain(0, 8, 4), &sources, 8, 4));
        let last = transition_frame(fade, 1_000, size, size).unwrap();
        assert_eq!(last, render(&plain(1, 8, 4), &sources, 8, 4));
        assert_eq!(transition_frame(fade, 5_000, size, size).unwrap(), last);
        // Midway: 220 · 0.5 + 20 · 0.5 = 120.
        let half = transition_frame(fade, 500, size, size).unwrap();
        for (x, y) in [(0, 0), (7, 3), (4, 2)] {
            assert_eq!(at(&half, 8, x, y), [120, 20, 120, 255]);
        }
        let quarter = transition_frame(fade, 250, size, size).unwrap();
        assert_eq!(at(&quarter, 8, 3, 1), [170, 20, 70, 255]);
    }

    #[test]
    fn a_wipe_crosses_the_canvas_toward_the_left() {
        use openrecord_domain::studio::Transition;
        let wipe = Transition::wipe(1_000).unwrap();
        // 100 wide, a soft band of 10: at 0.5 the front is at 55 from the
        // right side, so the incoming scene shows on the right.
        let half = transition_frame(wipe, 500, (100, 4), (100, 4)).unwrap();
        assert_eq!(at(&half, 100, 99, 2), BLUE);
        assert_eq!(at(&half, 100, 0, 2), RED);
        // Column 50 is 49.5 from the right: weight (55 − 49.5) / 10.
        assert!(near(at(&half, 100, 50, 2), [110, 20, 130, 255]));
        // At its start the outgoing scene alone, at its end the incoming.
        let start = transition_frame(wipe, 0, (100, 4), (100, 4)).unwrap();
        assert!((0..100).all(|x| at(&start, 100, x, 0) == RED));
        let end = transition_frame(wipe, 1_000, (100, 4), (100, 4)).unwrap();
        assert!((0..100).all(|x| at(&end, 100, x, 0) == BLUE));
    }

    #[test]
    fn a_wipe_crosses_the_canvas_and_not_the_whole_preview() {
        use openrecord_domain::studio::Transition;
        let wipe = Transition::wipe(1_000).unwrap();
        // The canvas is the left half: its band is 5 and the front at
        // 27.5 from its right side, column 50.
        let half = transition_frame(wipe, 500, (100, 4), (50, 4)).unwrap();
        assert_eq!(at(&half, 100, 49, 1), BLUE);
        assert_eq!(at(&half, 100, 10, 1), RED);
        let whole = transition_frame(wipe, 500, (100, 4), (100, 4)).unwrap();
        assert_ne!(at(&whole, 100, 49, 1), BLUE);
    }

    #[test]
    fn a_stinger_and_a_time_base_of_zero_are_not_mixed() {
        use openrecord_domain::studio::Transition;
        let stinger = Transition::stinger(1_000, 500).unwrap();
        assert!(transition_frame(stinger, 500, (4, 4), (4, 4)).is_err());
        let sources = [frame(2, 2, |_, _| RED), frame(2, 2, |_, _| BLUE)];
        let scene = plain(0, 4, 4);
        let frame = PreviewTransition {
            from: &scene,
            to: &scene,
            transition: Transition::fade(1_000).unwrap(),
            start: Timestamp::new(0, 0),
            now: Timestamp::new(1, 1_000),
            canvas: (4, 4),
        };
        assert!(CpuPreviewRenderer::new()
            .render_transition(&frame, &sources, 4, 4)
            .is_err());
    }
}
