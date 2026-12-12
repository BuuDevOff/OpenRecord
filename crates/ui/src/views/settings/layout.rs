//! Settings tab (TASK.md 11.7). Lists the planned categories; none is
//! implemented yet.

use gpui::{div, prelude::*, AnyElement, FontWeight};

use crate::components::{glass_panel, section_header};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

const CATEGORIES: [(&str, &str); 12] = [
    ("General", "Language, startup, updates channel"),
    ("Accounts", "Linked platform accounts (OAuth)"),
    (
        "Destinations",
        "Stream endpoints, keys, per-destination encoders",
    ),
    ("Output", "Encoders, bitrate, keyframes"),
    ("Recording", "Containers, naming, folders, splitting"),
    ("Recovery", "Replay buffer, disk reserve, recovery journal"),
    ("Video", "Canvases, resolutions, frame rates, color"),
    ("Audio", "Devices, tracks, routing, monitoring"),
    ("Hotkeys", "Global and in-app shortcuts"),
    ("Advanced", "Threads, GPU, diagnostics"),
    ("Privacy", "Telemetry (off by default), data retention"),
    ("Updates", "Release channel, signed updates"),
];

/// Render the Settings tab.
pub(super) fn render(palette: &Palette) -> AnyElement {
    let mut list = glass_panel(palette).w(px(560.0)).child(section_header(
        "Categories",
        Some("Not implemented yet".into()),
        palette,
    ));
    for (name, summary) in CATEGORIES {
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(spacing::M))
                .h(px(34.0))
                .px(px(spacing::S))
                .rounded(px(radius::SM))
                .child(
                    div()
                        .w(px(120.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child(summary),
                ),
        );
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(
            div()
                .text_size(px(font_size::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Settings"),
        )
        .child(div().text_color(palette.text_muted).child(
            "Advanced configuration lives here, away from the production view. \
             Each category arrives with the pipeline feature it configures.",
        ))
        .child(list)
        .into_any_element()
}
