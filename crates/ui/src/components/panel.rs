//! Glass panels, the light they catch, and section headers.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, FontWeight, Hsla,
    SharedString,
};

use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Angle of the sheen across glass, in degrees: light falling from the
/// upper left.
const SHEEN_ANGLE: f32 = 160.0;
/// Where the sheen has faded out, as a fraction of the gradient line.
const SHEEN_END: f32 = 0.55;

/// A translucent panel: thin border, a 1 px specular line along its top
/// edge, and a faint diagonal sheen. Children are laid out in a column.
pub fn glass_panel(palette: &Palette) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .p(px(spacing::M))
        .bg(palette.panel)
        .border_1()
        .border_color(palette.border)
        .rounded(px(radius::LG))
        .shadow(vec![rim(palette.specular)])
        .child(sheen(palette.sheen, radius::LG))
}

/// The 1 px specular line a glass surface catches along its top edge.
/// It is an inset shadow, so it follows the rounded corners and fades out
/// down their curve.
pub fn rim(color: Hsla) -> BoxShadow {
    BoxShadow::new(px(0.0), px(1.0), color).inset()
}

/// A diagonal sheen laid over the whole of a glass surface with corner
/// radius `outer_radius` and a 1 px border. It sits behind the surface's
/// content and takes no input.
pub fn sheen(color: Hsla, outer_radius: f32) -> Div {
    let faded = Hsla { a: 0.0, ..color };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        // Concentric with the outer corners, inside the 1 px border.
        .rounded(px(outer_radius - 1.0))
        .bg(linear_gradient(
            SHEEN_ANGLE,
            linear_color_stop(color, 0.0),
            linear_color_stop(faded, SHEEN_END),
        ))
}

/// Title at the top of a panel, with optional right-aligned metadata.
pub fn section_header(
    title: impl Into<SharedString>,
    meta: Option<SharedString>,
    palette: &Palette,
) -> Div {
    let row = div().flex().items_center().justify_between().child(
        div()
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_muted)
            .child(title.into()),
    );
    match meta {
        Some(meta) => row.child(
            div()
                .text_size(px(11.0))
                .text_color(palette.text_faint)
                .child(meta),
        ),
        None => row,
    }
}
