//! Labelled figures: a caption and a value in tabular digits, so changing
//! digits never shift what surrounds them.

use std::sync::Arc;

use gpui::{div, prelude::*, Div, FontFeatures, SharedString};

use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Height of a [`stat_row`], in logical pixels.
const ROW_HEIGHT: f32 = 22.0;

/// Font features for figures: tabular (fixed-width) digits.
pub fn tabular_digits() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// An inline figure: a caption `label` followed by `value` in a slot
/// `value_width` logical pixels wide, so the figures after it never move.
/// The value starts the slot, next to its own label: right-aligned, a
/// short value such as a dash sat closer to the next figure's label than
/// to its own.
pub fn stat(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    value_width: f32,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .text_size(px(font_size::CAPTION))
        .child(div().text_color(palette.text_faint).child(label.into()))
        .child(
            div()
                .w(px(value_width))
                .flex()
                .whitespace_nowrap()
                .text_color(palette.text_muted)
                .font_features(tabular_digits())
                .child(value.into()),
        )
}

/// A row of a figures panel: `label` on the left, `value` on the right.
pub fn stat_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(spacing::S))
        .h(px(ROW_HEIGHT))
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .text_color(palette.text_muted)
                .child(label.into()),
        )
        .child(
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_color(palette.text)
                .font_features(tabular_digits())
                .child(value.into()),
        )
}
