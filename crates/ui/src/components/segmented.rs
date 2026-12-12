//! Segmented control: a row of mutually exclusive options.

use gpui::{div, prelude::*, Div, ElementId, FontWeight, SharedString};

use super::OnChange;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// A segmented control over `options`, with `selected` highlighted. Picking
/// an option calls `on_select` with its index.
pub fn segmented(
    id: impl Into<SharedString>,
    options: &[SharedString],
    selected: usize,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Div {
    let id: SharedString = id.into();
    let mut row = div()
        .flex()
        .gap(px(spacing::XS))
        .p(px(3.0))
        .rounded(px(radius::MD))
        .bg(palette.track);
    for (index, label) in options.iter().enumerate() {
        let on_select = on_select.clone();
        let active = index == selected;
        let option = div()
            .id(ElementId::from((id.clone(), index)))
            .flex()
            .items_center()
            .justify_center()
            .h(px(28.0))
            .px(px(spacing::M))
            .rounded(px(radius::SM))
            .text_size(px(font_size::BODY))
            .cursor_pointer()
            .on_click(move |_, window, cx| on_select(index, window, cx))
            .child(label.clone());
        row = row.child(if active {
            option
                .bg(palette.shared.accent)
                .text_color(palette.shared.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
        } else {
            option.text_color(palette.text_muted)
        });
    }
    row
}
