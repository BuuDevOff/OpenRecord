//! Left rail: scenes and sources (TASK.md 11.4).
//!
//! No port lists scenes or sources yet, so both panels say so instead of
//! showing sample rows that would read as working features.

use gpui::{div, prelude::*, Div};

use super::layout::{panel_header, LEFT_RAIL};
use crate::components::{empty_state, glass_panel};
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Render the left rail.
pub(super) fn render(palette: &Palette) -> Div {
    div()
        .w(px(LEFT_RAIL))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .min_h(px(0.0))
        .child(
            glass_panel(palette)
                .child(panel_header("Scenes", palette))
                .child(empty_state(
                    "No scenes yet",
                    "Scenes arrive with the scene compositor.",
                    palette,
                )),
        )
        .child(
            glass_panel(palette)
                .flex_1()
                .min_h(px(0.0))
                .child(panel_header("Sources", palette))
                .child(empty_state(
                    "No sources yet",
                    "Sources arrive with the scene editor.",
                    palette,
                )),
        )
}
