//! On-demand drawers of the right rail: chat, performance and the
//! recordings library.

use gpui::{div, prelude::*, Context, Div, FontWeight, Role, SharedString};

use super::actions::CLOSE;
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
pub(super) fn chat(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    glass_panel(palette)
        .debug_selector(|| "chat-drawer".to_owned())
        .children(view.light.overlay(palette))
        .flex_1()
        .min_h(px(0.0))
        .child(panel_header("Chat", palette).child(close_button(
            "chat-close",
            "Close chat",
            palette,
            cx,
        )))
        // Under the header, like every other empty panel.
        .child(empty_state(
            "No chat yet",
            "Messages from your live channels will appear here. This build does not read \
             chat yet.",
            palette,
        ))
}

/// Render the recordings library's dock: its header and close button,
/// then the library itself (`super::library`).
pub(super) fn library(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    glass_panel(palette)
        .debug_selector(|| "library-drawer".to_owned())
        .children(view.light.overlay(palette))
        .flex_1()
        .min_h(px(0.0))
        .child(panel_header("Recordings", palette).child(close_button(
            "library-close",
            "Close the recordings",
            palette,
            cx,
        )))
        .child(view.library.clone())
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
            "Updated every second. A dash means not measured.",
            palette,
        ));

    glass_panel(palette)
        .debug_selector(|| "performance-drawer".to_owned())
        .children(view.light.overlay(palette))
        .flex_1()
        .min_h(px(0.0))
        .child(panel_header("Performance", palette).child(close_button(
            "performance-close",
            "Close performance",
            palette,
            cx,
        )))
        .child(body)
}

/// Figures of the stream and recording outputs: none exist yet. The pill
/// says why every one of them is a dash.
fn output_section(palette: &Palette) -> Div {
    let mut section = div().flex().flex_col().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(SECTION_TITLE))
            .child(section_title("Output", palette))
            .child(status_pill(
                "Not available yet",
                StatusTone::Neutral,
                palette,
            )),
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
    section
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
        .aria_keyshortcuts(CLOSE.aria)
        .on_click(cx.listener(|view, _, _, cx| view.close_drawer(cx)))
        .child("×")
}
