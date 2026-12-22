//! The point samplers an item can ask for (ADR-0293): `nearest()` and
//! `bicubic()` of layer.hlsl, computed in `f32` and in the same order.
//! The scene compositor and the preview on the CPU both draw with them.

use crate::cpu_scene::RgbaImage;
use crate::scene::LayerGeometry;

/// Texel coordinates lie far inside `i32`; the cast saturates past it.
#[allow(clippy::cast_possible_truncation)]
fn to_i32(value: f32) -> i32 {
    value as i32
}

/// The texel under the layer point `(lx, ly)`.
pub(crate) fn nearest(g: &LayerGeometry, image: &RgbaImage<'_>, lx: f32, ly: f32) -> [f32; 4] {
    let x = to_i32((g.crop_origin[0] + lx * g.to_source[0]).floor());
    let y = to_i32((g.crop_origin[1] + ly * g.to_source[1]).floor());
    let [left, top, right, bottom] = g.crop;
    image.texel(x.clamp(left, right - 1), y.clamp(top, bottom - 1))
}

/// The weights of the four texels around a point `t` past the second one,
/// on a Catmull-Rom curve. They add up to 1, and are 0, 1, 0, 0 at `t` 0:
/// a layer drawn at its source's size keeps every texel.
fn catmull_rom(t: f32) -> [f32; 4] {
    [
        ((-0.5 * t + 1.0) * t - 0.5) * t,
        (1.5 * t - 2.5) * t * t + 1.0,
        ((-1.5 * t + 2.0) * t + 0.5) * t,
        (0.5 * t - 0.5) * t * t,
    ]
}

/// The Catmull-Rom curve through the sixteen texels around the layer point
/// `(lx, ly)`, clamped to the crop. The curve passes above and below the
/// texels it goes through, so the result is brought back to a premultiplied
/// color: alpha in 0 to 1, each channel in 0 to 255 times alpha.
pub(crate) fn bicubic(g: &LayerGeometry, image: &RgbaImage<'_>, lx: f32, ly: f32) -> [f32; 4] {
    let sx = g.crop_origin[0] + lx * g.to_source[0] - 0.5;
    let sy = g.crop_origin[1] + ly * g.to_source[1] - 0.5;
    let fx = sx.floor();
    let fy = sy.floor();
    let wx = catmull_rom(sx - fx);
    let wy = catmull_rom(sy - fy);
    let [left, top, right, bottom] = g.crop;
    let mut sum = [0.0_f32; 4];
    for (row, dy) in wy.into_iter().zip(-1..) {
        let y = (to_i32(fy) + dy).clamp(top, bottom - 1);
        let mut line = [0.0_f32; 4];
        for (weight, dx) in wx.into_iter().zip(-1..) {
            let x = (to_i32(fx) + dx).clamp(left, right - 1);
            let texel = image.texel(x, y);
            for channel in 0..4 {
                line[channel] += texel[channel] * weight;
            }
        }
        for channel in 0..4 {
            sum[channel] += line[channel] * row;
        }
    }
    let alpha = sum[3].clamp(0.0, 1.0);
    let most = 255.0 * alpha;
    [
        sum[0].clamp(0.0, most),
        sum[1].clamp(0.0, most),
        sum[2].clamp(0.0, most),
        alpha,
    ]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::compositor::{CanvasFormat, Crop, Layer, Rect, Scene};
    use openrecord_domain::scene::ScaleFilter;
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

    use super::*;
    use crate::CpuSceneCompositor;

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

    /// Every texel tells its place.
    fn placed(x: u32, y: u32) -> [u8; 4] {
        let code = |value: u32| u8::try_from(value % 256).unwrap();
        [code(x * 20), code(y * 30), code(x * 7 + y * 11), 255]
    }

    fn draw(layer: Layer, source: &VideoFrame, size: (u32, u32)) -> Vec<[u8; 3]> {
        CpuSceneCompositor::new(CanvasFormat {
            width: size.0,
            height: size.1,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        })
        .unwrap()
        .compose_rgb(
            &Scene {
                background: [1, 2, 3],
                layers: vec![layer],
            },
            std::slice::from_ref(source),
        )
        .unwrap()
    }

    fn over(rect: Rect, scale_filter: ScaleFilter) -> Layer {
        Layer {
            scale_filter,
            ..Layer::new(0, rect)
        }
    }

    #[test]
    fn at_its_own_size_every_filter_keeps_every_texel() {
        let source = image(12, 8, placed);
        for filter in ScaleFilter::ALL {
            let drawn = draw(
                over(Rect::new(0.0, 0.0, 12.0, 8.0), filter),
                &source,
                (12, 8),
            );
            for y in 0..8 {
                for x in 0..12 {
                    let [r, g, b, _] = placed(x, y);
                    assert_eq!(
                        drawn[(y * 12 + x) as usize],
                        [r, g, b],
                        "{filter:?} {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn nearest_repeats_texels_and_never_mixes_two() {
        let source = image(4, 4, placed);
        let drawn = draw(
            over(Rect::new(0.0, 0.0, 12.0, 12.0), ScaleFilter::Nearest),
            &source,
            (12, 12),
        );
        for y in 0..12 {
            for x in 0..12 {
                let [r, g, b, _] = placed(x / 3, y / 3);
                assert_eq!(drawn[(y * 12 + x) as usize], [r, g, b], "{x},{y}");
            }
        }
        // Shrunk three times, one texel in nine stays: the middle one.
        let source = image(12, 12, placed);
        let drawn = draw(
            over(Rect::new(0.0, 0.0, 4.0, 4.0), ScaleFilter::Nearest),
            &source,
            (4, 4),
        );
        for y in 0..4 {
            for x in 0..4 {
                let [r, g, b, _] = placed(x * 3 + 1, y * 3 + 1);
                assert_eq!(drawn[(y * 4 + x) as usize], [r, g, b], "{x},{y}");
            }
        }
    }

    #[test]
    fn no_filter_reads_past_the_crop() {
        // Green everywhere but the crop, which is red.
        let source = image(10, 10, |x, y| {
            if (3..6).contains(&x) && (4..6).contains(&y) {
                [200, 0, 0, 255]
            } else {
                [0, 200, 0, 255]
            }
        });
        for filter in ScaleFilter::ALL {
            for (rect, turn) in [
                (Rect::new(0.0, 0.0, 16.0, 12.0), 0.0),
                (Rect::new(4.0, 4.0, 2.0, 2.0), 0.0),
                (Rect::new(3.0, 2.0, 9.0, 7.0), 30.0),
            ] {
                let layer = Layer {
                    crop: Some(Crop {
                        x: 3,
                        y: 4,
                        width: 3,
                        height: 2,
                    }),
                    rotation_degrees: turn,
                    ..over(rect, filter)
                };
                let drawn = draw(layer, &source, (16, 12));
                let inside: Vec<_> = drawn.iter().filter(|p| **p != [1, 2, 3]).collect();
                assert!(!inside.is_empty(), "{filter:?} at {rect:?}");
                assert!(
                    inside.iter().all(|p| **p == [200, 0, 0]),
                    "{filter:?} at {rect:?}: {inside:?}"
                );
            }
        }
    }

    #[test]
    fn bicubic_is_a_curve_through_the_texels_kept_in_range() {
        for t in [0.0, 0.125, 0.5, 0.875] {
            let sum: f32 = catmull_rom(t).iter().sum();
            assert!((sum - 1.0).abs() < 1e-6, "{t}: {sum}");
        }
        assert!(catmull_rom(0.5)
            .iter()
            .zip([-0.0625, 0.5625, 0.5625, -0.0625])
            .all(|(got, want)| (got - want).abs() < 1e-7));
        // A hard edge between a dark and a light half, over transparency.
        let source = image(8, 2, |x, _| {
            if x < 4 {
                [40, 40, 40, 255]
            } else {
                [220, 220, 220, 255]
            }
        });
        let at = |filter| -> Vec<u8> {
            draw(
                over(Rect::new(0.0, 0.0, 32.0, 8.0), filter),
                &source,
                (32, 8),
            )[..32]
                .iter()
                .map(|p| p[0])
                .collect()
        };
        let (cubic, linear) = (at(ScaleFilter::Bicubic), at(ScaleFilter::Bilinear));
        // The curve overshoots beside the edge, where bilinear is flat.
        assert!(cubic.iter().any(|v| *v < 40) && cubic.iter().any(|v| *v > 220));
        assert!(linear.iter().all(|v| (40..=220).contains(v)));
        // A step from 0 to 255 cannot pass either end.
        let edge = image(8, 2, |x, _| {
            if x < 4 {
                [0, 0, 0, 0]
            } else {
                [255, 255, 255, 255]
            }
        });
        let drawn = draw(
            over(Rect::new(0.0, 0.0, 32.0, 8.0), ScaleFilter::Bicubic),
            &edge,
            (32, 8),
        );
        assert_eq!(drawn[0], [1, 2, 3]);
        assert_eq!(drawn[31], [255, 255, 255]);
        assert!(drawn[..32].windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn area_averages_a_reduction_and_keeps_hard_texels_in_an_enlargement() {
        // One texel in four is white: every pixel of a half-size copy is
        // their mean, at any angle that keeps whole texels under it.
        let source = image(8, 8, |x, y| {
            let v = if x % 2 == 0 && y % 2 == 0 { 255 } else { 0 };
            [v, v, v, 255]
        });
        for turn in [0.0, 90.0, 180.0, 270.0] {
            let layer = Layer {
                rotation_degrees: turn,
                ..over(Rect::new(0.0, 0.0, 4.0, 4.0), ScaleFilter::Area)
            };
            let drawn = draw(layer, &source, (4, 4));
            assert!(drawn.iter().all(|p| *p == [64; 3]), "{turn}: {drawn:?}");
        }
        // Three times larger, each texel covers whole pixels.
        let small = image(4, 4, placed);
        assert_eq!(
            draw(
                over(Rect::new(0.0, 0.0, 12.0, 12.0), ScaleFilter::Area),
                &small,
                (12, 12)
            ),
            draw(
                over(Rect::new(0.0, 0.0, 12.0, 12.0), ScaleFilter::Nearest),
                &small,
                (12, 12)
            )
        );
    }

    #[test]
    fn an_enlargement_too_strong_to_measure_leaves_no_hole() {
        // One texel far from the origin, 4000 times larger: a pixel covers
        // less of it than an `f32` tells apart there.
        let source = image(9_001, 1, |x, _| {
            [u8::try_from(x / 9_000).unwrap() * 200, 0, 0, 255]
        });
        let layer = Layer {
            crop: Some(Crop {
                x: 9_000,
                y: 0,
                width: 1,
                height: 1,
            }),
            ..over(Rect::new(0.0, 0.0, 4_000.0, 4_000.0), ScaleFilter::Area)
        };
        let drawn = draw(layer, &source, (64, 64));
        assert!(drawn.iter().all(|p| *p == [200, 0, 0]));
    }
}
