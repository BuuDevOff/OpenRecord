//! Rows of labelled figures: a caption and a value in tabular digits, so
//! changing digits never shift what surrounds them. The transport bar's
//! readout draws its own figures, with their levels (ADR-0162).

use std::sync::Arc;

use gpui::{div, prelude::*, Div, FontFeatures, SharedString};

use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Height of a [`stat_row`], in logical pixels.
const ROW_HEIGHT: f32 = 22.0;

/// Font features for figures: tabular (fixed-width) digits.
pub fn tabular_digits() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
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

/// [`stat_row`] for a value nearly as wide as the panel: under its label,
/// so neither is cut. A dash, for what is not measured, stays beside it.
pub fn stat_lines(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    let value = value.into();
    if value.as_ref() == "\u{2014}" {
        return stat_row(label, value, palette);
    }
    div()
        .flex()
        .flex_col()
        .pb(px(spacing::XS))
        .child(
            div()
                .truncate()
                .text_color(palette.text_muted)
                .child(label.into()),
        )
        .child(
            div()
                .self_end()
                .whitespace_nowrap()
                .text_color(palette.text)
                .font_features(tabular_digits())
                .child(value),
        )
}
