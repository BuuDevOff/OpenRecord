//! Glass panels, the light they catch, the shadows and glow of what sits
//! on them, and section headers.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, FontWeight, Hsla,
    SharedString,
};

use crate::theme::{Palette, Shared};
use crate::tokens::{
    font_size, line_height, px, radius, spacing, with_alpha, Elevation, BLACK, WHITE,
};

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

/// The drop shadow of a surface at `elevation` (`tokens::elevation`).
pub fn lift(elevation: Elevation) -> BoxShadow {
    BoxShadow::new(px(0.0), px(elevation.y), with_alpha(BLACK, elevation.alpha))
        .blur_radius(px(elevation.blur))
}

/// The violet halo of a control at glow `level` (`tokens::glow`), a
/// fraction of the glow the user set.
pub fn halo(shared: &Shared, level: f32) -> BoxShadow {
    let color = Hsla {
        a: shared.glow.a * level,
        ..shared.glow
    };
    BoxShadow::new(px(0.0), px(0.0), color).blur_radius(shared.glow_radius * level)
}

/// The specular highlight a round knob `diameter` px wide catches near
/// its top: a soft white ellipse fading downwards. Add it as a child of
/// the knob, which must be `relative()` or `absolute()` and have a 1 px
/// border.
pub fn specular(diameter: f32) -> Div {
    let inner = diameter - 2.0;
    div()
        .absolute()
        .top(px(inner * 0.08))
        .left(px(inner * 0.2))
        .w(px(inner * 0.6))
        .h(px(inner * 0.36))
        .rounded_full()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(with_alpha(WHITE, 0.95), 0.0),
            linear_color_stop(with_alpha(WHITE, 0.0), 1.0),
        ))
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

/// Narrowest the words after a section title are drawn beside it: with
/// less room they go under it.
const META_MIN: f32 = 160.0;

/// Title at the top of a panel, with optional right-aligned metadata.
pub fn section_header(
    title: impl Into<SharedString>,
    meta: Option<SharedString>,
    palette: &Palette,
) -> Div {
    let title: SharedString = title.into();
    let row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(spacing::M))
        .child(
            div()
                .max_w_full()
                .text_size(px(font_size::LABEL))
                .line_height(px(line_height::LABEL))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_muted)
                .child(title.clone()),
        );
    let row = match meta {
        Some(meta) => row.child(
            div()
                .flex_1()
                .min_w(px(META_MIN))
                .text_right()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_faint)
                .child(meta),
        ),
        None => row,
    };
    // Settings search marks the section it found (`find_mark.rs`).
    super::find_mark::mark(&title, row)
}
