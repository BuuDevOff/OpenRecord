//! On-demand drawers of the right rail: chat, performance and the
//! recordings library.

use gpui::{
    div, prelude::*, Context, Div, FontWeight, Role, SharedString, Stateful, StyleRefinement,
    Toggled,
};

use openrecord_application::ports::panel_windows::PanelKind;

use super::actions::{CHAT, CLOSE};
use super::hotkeys::shown_shortcut;
use super::layout::panel_header;
use super::surfaces::Drawer;
use super::ProductionView;
use crate::components::{ghost_button, glass_panel, icon_button, stat_row, IconName, GHOST_HEIGHT};
use crate::locale::{language, say, text, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};
use crate::views::screen_reader;

/// Height of a section title row in the performance panel.
const SECTION_TITLE: f32 = 24.0;

/// Render the chat drawer (ADR-0232): its title, global or named after
/// the one platform the filter selects, its pin and hide buttons, then
/// the panel itself (`super::chat`).
pub(super) fn chat(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let language = language(cx);
    let pinned = view.surfaces.is_chat_pinned();
    let title = view.chat.read(cx).title(language);
    let pin = icon_button(
        "chat-pin",
        if pinned {
            IconName::Lock
        } else {
            IconName::LockOpen
        },
        pinned,
        palette,
    )
    .debug_selector(|| "chat-pin".to_owned())
    .role(Role::Button)
    .aria_label(text(
        if pinned { Key::ChatUnpin } else { Key::ChatPin },
        language,
    ))
    .aria_description(text(Key::ChatPinned, language))
    .aria_toggled(if pinned {
        Toggled::True
    } else {
        Toggled::False
    })
    .on_click(cx.listener(move |view, _, _, cx| {
        view.surfaces.set_chat_pinned(!pinned);
        view.request_redraw(cx);
    }));
    let hide = ghost_button("chat-hide", false, false, palette)
        .debug_selector(|| "chat-hide".to_owned())
        .w(px(GHOST_HEIGHT))
        .text_size(px(font_size::BODY + 1.0))
        .role(Role::Button)
        .aria_label(text(Key::ChatHide, language))
        .aria_keyshortcuts(shown_shortcut(cx, CHAT).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Chat, cx)))
        .child("×");
    glass_panel(palette)
        .debug_selector(|| "chat-drawer".to_owned())
        .children(view.light.overlay(palette))
        .flex_1()
        .min_h(px(0.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(spacing::S))
                .h(px(GHOST_HEIGHT))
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
                .children(view.panels.button(PanelKind::Chat, cx))
                .child(pin)
                .child(hide),
        )
        .child(view.chat.clone())
}

/// Render the recordings library's dock: its header and close button,
/// then the library itself (`super::library`), drawn from its cache
/// unless it changed or `read`, a screen reader is attached
/// (`views/screen_reader.rs`): the meters draw this page again up to 30
/// times a second, and a folder may hold a thousand recordings.
pub(super) fn library(
    view: &ProductionView,
    palette: &Palette,
    read: bool,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    glass_panel(palette)
        .debug_selector(|| "library-drawer".to_owned())
        .children(view.light.overlay(palette))
        .flex_1()
        .min_h(px(0.0))
        .child(
            panel_header(say(Key::PanelRecordings), palette)
                .children(view.panels.button(PanelKind::Recordings, cx))
                .child(close_button(
                    "library-close",
                    say(Key::PanelCloseRecordings),
                    palette,
                    cx,
                )),
        )
        .child(screen_reader::cached(
            view.library.clone(),
            StyleRefinement::default().w_full().flex_1().min_h(px(0.0)),
            read,
        ))
}

/// Render the performance panel.
pub(super) fn performance(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    glass_panel(palette)
        .debug_selector(|| "performance-drawer".to_owned())
        .children(view.light.overlay(palette))
        .flex_1()
        .min_h(px(0.0))
        .child(
            panel_header(say(Key::PanelPerformance), palette)
                .children(view.panels.button(PanelKind::Performance, cx))
                .child(close_button(
                    "performance-close",
                    say(Key::PanelClosePerformance),
                    palette,
                    cx,
                )),
        )
        .child(performance_body(view, palette, cx))
}

/// The figures of the performance panel, under its header in the dock or
/// alone in the panel's own window.
pub(super) fn performance_body(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let readout = &view.readout;
    div()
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
                    say(Key::PanelGpu),
                    readout.process_gpu.clone(),
                    palette,
                ))
                .child(stat_row(
                    say(Key::PanelMemory),
                    readout.process_memory.clone(),
                    palette,
                ))
                .child(stat_row(
                    say(Key::PanelVideoMemory),
                    readout.process_vram.clone(),
                    palette,
                )),
        )
        .child(
            section(say(Key::PanelSystem), palette)
                .child(stat_row("CPU", readout.system_cpu.clone(), palette))
                .child(stat_row(
                    say(Key::PanelGpu),
                    readout.system_gpu.clone(),
                    palette,
                ))
                .child(stat_row(
                    say(Key::PanelMemoryInUse),
                    readout.system_memory.clone(),
                    palette,
                )),
        )
        .child(view.stats.clone())
        .child(super::stats::uploads(
            &view.channels.uploads(),
            crate::locale::language(cx),
            palette,
        ))
        .child(caption(say(Key::PanelUpdated), palette))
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
        .aria_keyshortcuts(shown_shortcut(cx, CLOSE).aria)
        .on_click(cx.listener(|view, _, _, cx| view.close_drawer(cx)))
        .child("×")
}
