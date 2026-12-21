//! Blend modes of scene layers (ADR-0103), and the CPU reference of the
//! fixed-function blend the Direct3D 11 compositor sets for each
//! (`crates/gpu/src/d3d11/blend.rs`).
//!
//! The canvas holds premultiplied R'G'B' in 0..255 and an alpha of 1. With
//! `s` a layer pixel (premultiplied, times the layer opacity) and `d` the
//! canvas under it, in straight colors `cs = s.rgb / s.a`:
//!
//! - Normal: `s + d · (1 − s.a)`, the layer over the canvas.
//! - Additive: `s + d`, linear dodge. Sums above 255 stay on the float
//!   canvas and are clamped when it is quantized, as on the GPU.
//! - Multiply: `s.a · (cs · d / 255) + (1 − s.a) · d`.
//! - Screen: `s.a · (cs + d − cs · d / 255) + (1 − s.a) · d`, that is
//!   `s + d · (1 − s / 255)`.
//!
//! The port's [`BlendMode`] carries the four modes (ADR-0127), so a layer
//! brings its own to `compose` and transitions; the `compose_blended`
//! methods of the compositors still override them per layer.

use openrecord_application::ports::compositor::{BlendMode, CompositorError};

use crate::cpu_scene::ALPHA_SCALE;

/// How a layer is mixed with the canvas under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LayerBlend {
    /// Source over: the layer covers the canvas by its alpha.
    #[default]
    Normal,
    /// The layer's premultiplied color added to the canvas (linear dodge).
    Additive,
    /// The canvas multiplied by the layer's color, mixed by its alpha:
    /// white leaves the canvas as it is, black makes it black.
    Multiply,
    /// The inverse of multiplying the inverses: black leaves the canvas as
    /// it is, white makes it white.
    Screen,
}

impl LayerBlend {
    /// Every mode.
    pub const ALL: [Self; 4] = [Self::Normal, Self::Additive, Self::Multiply, Self::Screen];
}

impl From<BlendMode> for LayerBlend {
    fn from(mode: BlendMode) -> Self {
        match mode {
            BlendMode::Normal => Self::Normal,
            BlendMode::Additive => Self::Additive,
            BlendMode::Multiply => Self::Multiply,
            BlendMode::Screen => Self::Screen,
        }
    }
}

/// Check `blends`, given for a scene of `layers` layers: empty (every
/// layer keeps its own mode) or one mode per layer.
pub(crate) fn check_blends(blends: &[LayerBlend], layers: usize) -> Result<(), CompositorError> {
    if blends.is_empty() || blends.len() == layers {
        Ok(())
    } else {
        Err(CompositorError::Unsupported(format!(
            "{} blend modes for {layers} layers; give none or one per layer",
            blends.len()
        )))
    }
}

/// `destination` after blending the layer pixel `source` (premultiplied,
/// times the opacity) onto it with `mode`: the products and sums the
/// layer shader's output and the blend state make, in the same order.
pub(crate) fn blend(mode: LayerBlend, source: [f32; 4], destination: &mut [f32; 4]) {
    match mode {
        LayerBlend::Normal => {
            let keep = 1.0 - source[3];
            for channel in 0..4 {
                destination[channel] = source[channel] + destination[channel] * keep;
            }
        }
        LayerBlend::Additive => {
            for channel in 0..3 {
                // ONE, ONE: the sum, which IEEE addition gives in either order.
                destination[channel] += source[channel];
            }
            destination[3] = source[3] + destination[3] * (1.0 - source[3]);
        }
        LayerBlend::Multiply => {
            // layer.hlsl leaves (s.rgb · k, s.a); DEST_COLOR, INV_SRC_ALPHA.
            let keep = 1.0 - source[3];
            for channel in 0..3 {
                let out = source[channel] * ALPHA_SCALE;
                destination[channel] = out * destination[channel] + destination[channel] * keep;
            }
            destination[3] = source[3] + destination[3] * keep;
        }
        LayerBlend::Screen => {
            // layer.hlsl leaves (s.rgb · k, 255); SRC_ALPHA,
            // INV_SRC_COLOR; the alpha stays (ZERO, ONE).
            for channel in 0..3 {
                let out = source[channel] * ALPHA_SCALE;
                destination[channel] = out * 255.0 + destination[channel] * (1.0 - out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canvas pixel after blending an opaque `color` (straight R'G'B',
    /// alpha `alpha`) onto the opaque `under`.
    fn mixed(mode: LayerBlend, color: [f32; 3], alpha: f32, under: [f32; 3]) -> [f32; 3] {
        let source = [color[0] * alpha, color[1] * alpha, color[2] * alpha, alpha];
        let mut destination = [under[0], under[1], under[2], 1.0];
        blend(mode, source, &mut destination);
        assert!(
            (destination[3] - 1.0).abs() < 1e-6,
            "{mode:?} keeps the canvas opaque"
        );
        [destination[0], destination[1], destination[2]]
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn opaque_layers_follow_the_textbook_formulas() {
        let under = [200.0, 100.0, 0.0];
        let color = [255.0, 51.0, 102.0];
        assert!(close(mixed(LayerBlend::Normal, color, 1.0, under), color));
        assert!(close(
            mixed(LayerBlend::Additive, color, 1.0, under),
            [455.0, 151.0, 102.0]
        ));
        // cs · cd / 255.
        assert!(close(
            mixed(LayerBlend::Multiply, color, 1.0, under),
            [200.0, 20.0, 0.0]
        ));
        // cs + cd − cs · cd / 255.
        assert!(close(
            mixed(LayerBlend::Screen, color, 1.0, under),
            [255.0, 131.0, 102.0]
        ));
    }

    #[test]
    fn neutral_colors_leave_the_canvas_as_it_is() {
        let under = [12.0, 130.0, 250.0];
        let white = [255.0; 3];
        let black = [0.0; 3];
        assert!(close(mixed(LayerBlend::Multiply, white, 1.0, under), under));
        assert!(close(mixed(LayerBlend::Screen, black, 1.0, under), under));
        assert!(close(mixed(LayerBlend::Additive, black, 1.0, under), under));
        assert!(close(mixed(LayerBlend::Multiply, black, 1.0, under), black));
        assert!(close(mixed(LayerBlend::Screen, white, 1.0, under), white));
    }

    #[test]
    fn transparent_layers_change_nothing_and_alpha_mixes_linearly() {
        let under = [40.0, 80.0, 160.0];
        let color = [255.0, 0.0, 128.0];
        for mode in LayerBlend::ALL {
            assert!(close(mixed(mode, color, 0.0, under), under), "{mode:?}");
            // Half alpha lands halfway between the canvas and the opaque
            // result, except Additive, which adds the premultiplied color.
            let opaque = mixed(mode, color, 1.0, under);
            let half = mixed(mode, color, 0.5, under);
            let expected: [f32; 3] = if mode == LayerBlend::Additive {
                std::array::from_fn(|c| under[c] + color[c] * 0.5)
            } else {
                std::array::from_fn(|c| f32::midpoint(under[c], opaque[c]))
            };
            assert!(close(half, expected), "{mode:?}: {half:?} vs {expected:?}");
        }
    }

    #[test]
    fn every_port_and_scene_mode_maps_to_its_own() {
        use openrecord_domain::scene::BlendMode as SceneMode;
        for (scene, port, layer) in [
            (SceneMode::Normal, BlendMode::Normal, LayerBlend::Normal),
            (
                SceneMode::Additive,
                BlendMode::Additive,
                LayerBlend::Additive,
            ),
            (
                SceneMode::Multiply,
                BlendMode::Multiply,
                LayerBlend::Multiply,
            ),
            (SceneMode::Screen, BlendMode::Screen, LayerBlend::Screen),
        ] {
            assert_eq!(BlendMode::from(scene), port);
            assert_eq!(LayerBlend::from(BlendMode::from(scene)), layer);
        }
        assert_eq!(LayerBlend::default(), LayerBlend::Normal);
    }

    mod scenes {
        use std::sync::Arc;

        use openrecord_application::ports::compositor::{CanvasFormat, Layer, Rect, Scene};
        use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

        use crate::{CpuSceneCompositor, LayerBlend};

        fn compositor() -> CpuSceneCompositor {
            CpuSceneCompositor::new(CanvasFormat {
                width: 4,
                height: 2,
                pixel_format: PixelFormat::Nv12,
                color_space: ColorSpace::BT709_SDR,
            })
            .unwrap()
        }

        /// A 1x1 BGRA frame of `[r, g, b, a]`.
        fn pixel([r, g, b, a]: [u8; 4]) -> VideoFrame {
            VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 1,
                height: 1,
                stride: 4,
                data: Arc::from(vec![b, g, r, a].into_boxed_slice()),
                color_space: ColorSpace::SRGB,
                pts: Timestamp::new(0, 60),
            }
        }

        /// A gray background, an off-canvas layer, then one gray layer over
        /// each half of the canvas.
        fn scene() -> Scene {
            Scene {
                background: [100, 100, 100],
                layers: vec![
                    Layer::new(0, Rect::new(-50.0, -50.0, 2.0, 2.0)),
                    Layer::new(0, Rect::new(0.0, 0.0, 2.0, 2.0)),
                    Layer::new(0, Rect::new(2.0, 0.0, 2.0, 2.0)),
                ],
            }
        }

        #[test]
        fn modes_apply_to_layers_by_their_index_in_the_scene() {
            let gray = pixel([200, 200, 200, 255]);
            let blends = [
                LayerBlend::Additive,
                LayerBlend::Multiply,
                LayerBlend::Screen,
            ];
            let rgb = compositor()
                .compose_blended_rgb(&scene(), &blends, &[gray])
                .unwrap();
            // 200 · 100 / 255 = 78.4; 200 + 100 − 78.4 = 221.6.
            assert_eq!(rgb[0], [78; 3]);
            assert_eq!(rgb[3], [222; 3]);
        }

        #[test]
        fn no_modes_is_compose_and_a_wrong_count_is_refused() {
            let sources = [pixel([10, 200, 90, 128])];
            let compositor = compositor();
            assert_eq!(
                compositor
                    .compose_blended_rgb(&scene(), &[], &sources)
                    .unwrap(),
                compositor.compose_rgb(&scene(), &sources).unwrap()
            );
            let error = compositor
                .compose_blended_rgb(&scene(), &[LayerBlend::Screen; 2], &sources)
                .unwrap_err();
            assert!(
                error.to_string().contains("2 blend modes for 3 layers"),
                "{error}"
            );
        }
    }
}
