//! On-demand drawers of the right rail: chat and performance.

use gpui::{div, prelude::*, Context, Div, FontWeight, Role, SharedString};

use super::actions::{aria_shortcut, CLOSE_KEYS};
use super::layout::panel_header;
use super::readout::DASH;
use super::ProductionView;
use crate::components::{
    empty_state, ghost_button, glass_panel, stat_row, status_pill, StatusTone, GHOST_HEIGHT,
};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Height of a section title row in the performance panel.
const SECTION_TITLE: f32 = 24.0;

/// Render the chat drawer.
pub(super) fn chat(palette: &Palette, cx: &mut Context<'_, ProductionView>) -> Div {
    glass_panel(palette)
        .flex_1()
        .min_h(px(0.0))
        .child(panel_header("Chat", palette).child(close_button(
            "chat-close",
            "Close chat",
            palette,
            cx,
        )))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .justify_center()
                .child(empty_state(
                    "Chat is not connected",
                    "Messages from your channels will appear here once chat is supported.",
                    palette,
                )),
        )
}

/// Render the performance panel.
pub(super) fn performance(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let readout = &view.readout;
    let body = div()
        .id("performance-body")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .child(
            section("Open Record", palette)
                .child(stat_row("CPU", readout.process_cpu.clone(), palette))
                .child(stat_row(
                    "GPU, busiest engine",
                    readout.process_gpu.clone(),
                    palette,
                ))
                .child(stat_row("Memory", readout.process_memory.clone(), palette))
                .child(stat_row(
                    "Video memory",
                    readout.process_vram.clone(),
                    palette,
                )),
        )
        .child(
            section("System", palette)
                .child(stat_row("CPU", readout.system_cpu.clone(), palette))
                .child(stat_row(
                    "GPU, busiest engine",
                    readout.system_gpu.clone(),
                    palette,
                ))
                .child(stat_row(
                    "Memory in use",
                    readout.system_memory.clone(),
                    palette,
                )),
        )
        .child(output_section(palette))
        .child(caption(
            "Sampled every second while this tab is visible. A dash means not measured on this \
             system.",
            palette,
        ));

    glass_panel(palette)
        .flex_1()
        .min_h(px(0.0))
        .child(panel_header("Performance", palette).child(close_button(
            "performance-close",
            "Close the performance panel",
            palette,
            cx,
        )))
        .child(body)
}

/// Figures of the stream and recording outputs: none exist yet.
fn output_section(palette: &Palette) -> Div {
    let mut section = div().flex().flex_col().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(SECTION_TITLE))
            .child(section_title("Output", palette))
            .child(status_pill("Not wired", StatusTone::Neutral, palette)),
    );
    for label in [
        "Dropped frames",
        "Encoder frame rate",
        "Render time",
        "Upload",
        "Audio underruns",
    ] {
        section = section.child(stat_row(label, DASH, palette));
    }
    section.child(caption(
        "Not measured: the stream and recording pipeline is not wired yet.",
        palette,
    ))
}

fn section(title: &'static str, palette: &Palette) -> Div {
    div().flex().flex_col().child(
        div()
            .flex()
            .items_center()
            .h(px(SECTION_TITLE))
            .child(section_title(title, palette)),
    )
}

fn section_title(title: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_faint)
        .child(title)
}

fn caption(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(text.into())
}

/// The × at the end of a drawer header. Esc does the same.
fn close_button(
    id: &'static str,
    label: &'static str,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> impl IntoElement {
    ghost_button(id, false, false, palette)
        .w(px(GHOST_HEIGHT))
        .text_size(px(font_size::BODY + 1.0))
        .role(Role::Button)
        .aria_label(label)
        .aria_keyshortcuts(aria_shortcut(CLOSE_KEYS))
        .on_click(cx.listener(|view, _, _, cx| view.close_drawer(cx)))
        .child("×")
}
