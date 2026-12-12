//! Segmented control: a sunken well of mutually exclusive options, the
//! selected one raised in lit violet glass.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, ElementId, FontWeight,
    SharedString,
};

use super::OnChange;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Padding of the well around the options.
const INSET: f32 = 3.0;
/// Height of an option.
const OPTION_HEIGHT: f32 = 28.0;

/// A segmented control over `options`, with `selected` highlighted. Picking
/// an option calls `on_select` with its index. The control is as wide as
/// its options.
pub fn segmented(
    id: impl Into<SharedString>,
    options: &[SharedString],
    selected: usize,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Div {
    let id: SharedString = id.into();
    let shared = palette.shared;
    let mut well = div()
        .flex()
        .gap(px(2.0))
        .p(px(INSET))
        .rounded(px(radius::MD))
        .bg(palette.well)
        .border_1()
        .border_color(palette.border)
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(2.0))
            .inset()]);
    for (index, label) in options.iter().enumerate() {
        let on_select = on_select.clone();
        let option = div()
            .id(ElementId::from((id.clone(), index)))
            .flex()
            .items_center()
            .justify_center()
            .h(px(OPTION_HEIGHT))
            .px(px(spacing::M + 2.0))
            // Concentric with the well: its radius, less border and inset.
            .rounded(px(radius::MD - 1.0 - INSET))
            .text_size(px(font_size::BODY))
            // One weight for every state, so selecting never shifts widths.
            .font_weight(FontWeight::MEDIUM)
            .on_click(move |_, window, cx| on_select(index, window, cx))
            .child(label.clone());
        well = well.child(if index == selected {
            option
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(shared.accent_top, 0.0),
                    linear_color_stop(shared.accent, 1.0),
                ))
                .text_color(shared.on_accent)
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset(),
                    BoxShadow::new(px(0.0), px(1.0), shared.drop).blur_radius(px(2.0)),
                    BoxShadow::new(px(0.0), px(0.0), shared.glow).blur_radius(shared.glow_radius),
                ])
        } else {
            let (text, hover) = (palette.text, palette.raised);
            option
                .cursor_pointer()
                .text_color(palette.text_muted)
                .hover(move |style| style.text_color(text).bg(hover))
        });
    }
    div().flex().child(well)
}
