//! Native tab bar.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, relative, AnimationExt, BoxShadow, Div,
    ElementId, FontWeight, Hsla, SharedString,
};

use super::{motion, OnChange};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// A row of tabs. Under the active one runs a streak of violet light,
/// brightest at its centre, which grows out from the centre when the tab
/// is picked. Picking a tab calls `on_select` with its index.
pub fn tab_bar(
    labels: &[SharedString],
    active: usize,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Div {
    let mut row = div().flex().items_end().gap(px(spacing::XS)).h(px(40.0));
    for (index, label) in labels.iter().enumerate() {
        let on_select = on_select.clone();
        let is_active = index == active;
        let underline = if is_active {
            streak(palette)
                .with_animation(
                    ("tab-streak", index),
                    motion::entrance(motion::ENTER),
                    |streak, at| streak.w(relative(at)),
                )
                .into_any_element()
        } else {
            div().h(px(2.0)).w_full().into_any_element()
        };
        let hover = palette.text;
        let tab = div()
            .id(ElementId::from(("tab", index)))
            // Above the title bar's drag area: a press on a tab is the
            // tab's, never the start of a window move.
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .px(px(spacing::M))
            .cursor_pointer()
            .text_size(px(font_size::BODY))
            // One weight for every state, so switching tabs never shifts them.
            .font_weight(FontWeight::MEDIUM)
            .on_click(move |_, window, cx| on_select(index, window, cx))
            .child(div().child(label.clone()))
            .child(underline);
        row = row.child(if is_active {
            tab.text_color(palette.text)
        } else {
            tab.text_color(palette.text_muted)
                .hover(move |style| style.text_color(hover))
        });
    }
    row
}

/// A 2 px streak of light that fades out towards both ends.
fn streak(palette: &Palette) -> Div {
    let core = palette.shared.accent_hover;
    let faded = Hsla { a: 0.0, ..core };
    let half = |from: Hsla, to: Hsla| {
        div().flex_1().h_full().bg(linear_gradient(
            90.0,
            linear_color_stop(from, 0.0),
            linear_color_stop(to, 1.0),
        ))
    };
    div()
        .flex()
        .h(px(2.0))
        .w_full()
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
            .blur_radius(palette.shared.glow_radius)])
        .child(half(faded, core))
        .child(half(core, faded))
}
