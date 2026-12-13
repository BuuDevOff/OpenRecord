//! Preview stage: the PC 16:9 and Mobile 9:16 canvases side by side, as
//! large as the stage allows (TASK.md 11.4).
//!
//! The canvases are empty wells: no program output exists until the scene
//! compositor is wired. Their size comes from the stage's laid-out size
//! through `gpui::container_query`
//! (<https://docs.rs/gpui/0.3.0/gpui/fn.container_query.html>).

use gpui::{
    container_query, div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, Pixels,
    Size,
};

use super::layout::{header_meta, panel_header};
use crate::components::glass_panel;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Width over height of the PC canvas.
const PC_ASPECT: f32 = 16.0 / 9.0;
/// Width over height of the Mobile canvas.
const MOBILE_ASPECT: f32 = 9.0 / 16.0;
/// Space between the two canvases.
const GAP: f32 = spacing::L;
/// Height of the label chip in a canvas corner.
const CHIP_HEIGHT: f32 = 20.0;

/// Height of canvases with the given `aspects` (width over height) laid
/// out in a row with `gap` between them, as tall as fits in `width` by
/// `height`. Floored to whole pixels; never negative.
pub fn fit_canvas_height(width: f32, height: f32, aspects: &[f32], gap: f32) -> f32 {
    let total_aspect: f32 = aspects.iter().sum();
    if total_aspect <= 0.0 {
        return 0.0;
    }
    let gaps: f32 = aspects.iter().skip(1).map(|_| gap).sum();
    let width_bound = (width - gaps) / total_aspect;
    width_bound.min(height).max(0.0).floor()
}

/// Render the preview stage.
pub(super) fn render(palette: &Palette) -> Div {
    let colors = *palette;
    glass_panel(palette)
        .flex_1()
        .min_h(px(0.0))
        .child(panel_header("Preview", palette).child(header_meta(
            "No program output yet: the scene compositor is not wired",
            palette,
        )))
        .child(
            div().flex_1().min_h(px(0.0)).relative().child(
                container_query(move |size, _, _| canvases(size, &colors))
                    .absolute()
                    .top_0()
                    .left_0(),
            ),
        )
}

fn canvases(size: Size<Pixels>, palette: &Palette) -> Div {
    let height = fit_canvas_height(
        size.width.as_f32(),
        size.height.as_f32(),
        &[PC_ASPECT, MOBILE_ASPECT],
        GAP,
    );
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(GAP))
        .child(canvas("PC · 16:9", PC_ASPECT, height, palette))
        .child(canvas("Mobile · 9:16", MOBILE_ASPECT, height, palette))
}

/// An empty canvas well `height` pixels tall, labelled in its corner. The
/// well deepens towards ink along the diagonal; it is opaque unless the
/// user turned opaque canvases off in Display.
fn canvas(label: &'static str, aspect: f32, height: f32, palette: &Palette) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px((height * aspect).floor()))
        .h(px(height))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(linear_gradient(
            135.0,
            linear_color_stop(palette.canvas, 0.0),
            linear_color_stop(palette.canvas_deep, 1.0),
        ))
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(3.0))
            .inset()])
        .child(
            div()
                .absolute()
                .top(px(spacing::S))
                .left(px(spacing::S))
                .flex()
                .items_center()
                .h(px(CHIP_HEIGHT))
                .px(px(spacing::S))
                .rounded(px(radius::SM))
                .bg(palette.panel_strong)
                .border_1()
                .border_color(palette.border)
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(label),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASPECTS: [f32; 2] = [PC_ASPECT, MOBILE_ASPECT];

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_wide_stage_is_bound_by_its_height() {
        assert!(close(
            fit_canvas_height(4000.0, 400.0, &ASPECTS, 16.0),
            400.0
        ));
    }

    #[test]
    fn a_narrow_stage_is_bound_by_its_width() {
        // (832 - 16) / (16/9 + 9/16) = 348.67…, floored.
        let height = fit_canvas_height(832.0, 590.0, &ASPECTS, 16.0);
        assert!(close(height, 348.0), "height {height}");
        let used = height * PC_ASPECT + height * MOBILE_ASPECT + 16.0;
        assert!(used <= 832.0);
    }

    #[test]
    fn one_canvas_has_no_gap() {
        assert!(close(
            fit_canvas_height(160.0, 500.0, &[16.0 / 9.0], 16.0),
            90.0
        ));
    }

    #[test]
    fn no_space_or_no_canvas_gives_zero() {
        assert!(close(fit_canvas_height(10.0, 400.0, &ASPECTS, 16.0), 0.0));
        assert!(close(fit_canvas_height(-50.0, -10.0, &ASPECTS, 16.0), 0.0));
        assert!(close(fit_canvas_height(800.0, 400.0, &[], 16.0), 0.0));
    }
}
