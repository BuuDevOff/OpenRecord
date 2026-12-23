//! The layout of a scene on a canvas of any size: the one the user
//! arranged on the stage.
//!
//! Items are placed in pixels of the stage, which is 1920 × 1080, or
//! 1080 × 1920 for a canvas taller than wide (ADR-0029, ADR-0291). A
//! canvas of another size draws that layout larger or smaller, so that a
//! recording at 1280 × 720 shows what the stage shows and not its top left
//! part. On a canvas of another shape the whole stage is drawn, from the
//! top left corner, and what is left on the right or below shows the items
//! placed past the edge of the stage.

use openrecord_domain::canvas::Size;

/// The stage of a canvas that is not taller than wide.
const WIDE: Size = Size::new(1920, 1080);
/// The stage of a canvas taller than wide.
const TALL: Size = Size::new(1080, 1920);

/// How a canvas draws a scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Layout {
    /// The size the scene is laid out on, in the pixels of its items.
    pub size: Size,
    /// How much larger the canvas is than `size`.
    pub scale: f64,
}

impl Layout {
    /// A layout in the canvas's own pixels.
    pub(crate) const fn in_pixels_of(canvas: Size) -> Self {
        Self {
            size: canvas,
            scale: 1.0,
        }
    }

    /// The layout arranged on the stage, drawn on `canvas`.
    pub(crate) fn of_stage(canvas: Size) -> Self {
        let stage = if canvas.width < canvas.height {
            TALL
        } else {
            WIDE
        };
        let ratio = |canvas: u32, stage: u32| f64::from(canvas) / f64::from(stage);
        let scale = ratio(canvas.width, stage.width).min(ratio(canvas.height, stage.height));
        if scale <= 0.0 {
            return Self::in_pixels_of(canvas);
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let laid = |canvas: u32| (f64::from(canvas) / scale).round() as u32;
        Self {
            size: Size::new(laid(canvas.width), laid(canvas.height)),
            scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_canvas_of_the_stage_s_shape_draws_the_whole_stage_and_nothing_else() {
        for (canvas, stage) in [
            ((1920, 1080), WIDE),
            ((1280, 720), WIDE),
            ((3840, 2160), WIDE),
            ((640, 360), WIDE),
            ((1080, 1920), TALL),
            ((720, 1280), TALL),
        ] {
            let layout = Layout::of_stage(Size::new(canvas.0, canvas.1));
            assert_eq!(layout.size, stage, "{canvas:?}");
            let drawn = f64::from(stage.width) * layout.scale;
            assert!((drawn - f64::from(canvas.0)).abs() < 1e-6, "{canvas:?}");
        }
    }

    #[test]
    fn a_canvas_of_another_shape_keeps_the_whole_stage_and_has_room_left() {
        let wider = Layout::of_stage(Size::new(2560, 1080));
        assert_eq!((wider.size, wider.scale), (Size::new(2560, 1080), 1.0));
        let square = Layout::of_stage(Size::new(960, 960));
        assert_eq!((square.size, square.scale), (Size::new(1920, 1920), 0.5));
        let taller = Layout::of_stage(Size::new(540, 1920));
        assert_eq!((taller.size, taller.scale), (Size::new(1080, 3840), 0.5));
    }
}
