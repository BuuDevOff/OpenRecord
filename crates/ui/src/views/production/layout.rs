//! Production tab: page composition (TASK.md 11.4 to 11.6).
//!
//! Three columns over a transport bar. The left rail holds scenes and
//! sources; the centre holds the preview stage, which takes every pixel
//! the rails leave, over the mixer dock; the right rail holds the channels
//! and at most one on-demand drawer, so no surface ever covers the
//! preview. See `docs/design/visual-direction.md`, "Production workspace".

use gpui::{div, prelude::*, Context, Div, FontWeight, SharedString};

use super::surfaces::Drawer;
use super::{channels, drawers, mixer, stage, transport, ProductionView};
use crate::components::{GHOST_HEIGHT, GHOST_LINE_HEIGHT};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Width of the left rail, in logical pixels.
pub(super) const LEFT_RAIL: f32 = 232.0;
/// Width of the right rail.
pub(super) const RIGHT_RAIL: f32 = 296.0;

/// Render the Production tab. A `compact` window gets the narrow
/// transport bar.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    compact: bool,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .gap(px(spacing::M))
                .child(view.scenes.clone())
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(spacing::M))
                        .child(stage::render(palette))
                        .child(mixer::render(view, palette, cx)),
                )
                .child(right_rail(view, palette, cx)),
        )
        .child(transport::render(view, palette, compact, cx))
}

fn right_rail(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let drawer = view.surfaces.drawer();
    let rail = div()
        .w(px(RIGHT_RAIL))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .min_h(px(0.0))
        .child(channels::render(view, palette, drawer.is_some(), cx));
    match drawer {
        Some(Drawer::Chat) => rail.child(drawers::chat(palette, cx)),
        Some(Drawer::Performance) => rail.child(drawers::performance(view, palette, cx)),
        None => rail,
    }
}

/// The header row of a Production panel: its title, then whatever the
/// caller appends (metadata, quiet buttons), on one 28 px line. Every run
/// on it shares the quiet buttons' even line box, so the 12 px title, the
/// 11 px metadata and the button labels sit on one baseline.
pub(super) fn panel_header(title: &'static str, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::S))
        .h(px(GHOST_HEIGHT))
        .line_height(px(GHOST_LINE_HEIGHT))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_muted)
                .child(title),
        )
}

/// Metadata at the end of a panel header, such as a count.
pub(super) fn header_meta(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(text.into())
}
