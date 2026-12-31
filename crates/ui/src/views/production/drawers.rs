//! On-demand drawers of the right rail: chat, performance and the
//! recordings library.

use gpui::{
    div, prelude::*, App, Context, Div, ElementId, FontWeight, Role, SharedString, Stateful,
    StyleRefinement, Toggled, Window,
};

use openrecord_application::ports::panel_windows::PanelKind;

use super::actions::{CHAT, CLOSE};
use super::hotkeys::shown_shortcut;
use super::layout::panel_header;
use super::panels::join_strip;
use super::surfaces::Drawer;
use super::transport::reachable;
use super::ProductionView;
use crate::components::{
    glass_panel, icon_button, kept_focus, stat_lines, stat_row, tooltip, IconName, GHOST_HEIGHT,
};
use crate::locale::{language, say, text, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::screen_reader;

/// Height of a section title row in the performance panel.
const SECTION_TITLE: f32 = 24.0;

/// `button` of a drawer's header, whose only content is a glyph: a Tab
/// stop with the shared focus ring, named `label` by its tooltip. Its
/// focus lasts as long as the drawer shows.
fn header_button(
    button: Stateful<Div>,
    id: &'static str,
    label: &'static str,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let key = |part: &'static str| ElementId::from((ElementId::from(id), part));
    let focus = kept_focus(key("focus"), window, cx);
    let button = button
        .role(Role::Button)
        .aria_label(label)
        .debug_selector(|| id.to_owned());
    let button = tooltip(button, key("tip"), label, &focus, palette, window, cx);
    reachable(button, &focus, radius::SM, palette, window)
}

/// Render the chat drawer (ADR-0232): its title, global or named after
/// the one platform the filter selects, its pin and hide buttons, then
/// the panel itself (`super::chat`).
pub(super) fn chat(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let language = language(cx);
    let pinned = view.surfaces.is_chat_pinned();
    let title = view.chat.read(cx).title(language);
    let pin = icon_button("chat-pin", IconName::Pin, pinned, palette)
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
    let pin_label = text(if pinned { Key::ChatUnpin } else { Key::ChatPin }, language);
    let pin = header_button(pin, "chat-pin", pin_label, palette, window, cx);
    let hide = icon_button("chat-hide", IconName::Close, false, palette)
        .aria_keyshortcuts(shown_shortcut(cx, CHAT).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Chat, cx)));
    let hide_label = text(Key::ChatHide, language);
    let hide = header_button(hide, "chat-hide", hide_label, palette, window, cx);
    glass_panel(palette)
        .debug_selector(|| "chat-drawer".to_owned())
        .children(view.light.overlay("drawer", palette))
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
        .children(view.panels.chat_waits().then(|| join_strip(palette, cx)))
        .child(view.chat.clone())
}

/// Render the recordings library's dock: its header and close button,
/// then the library itself (`super::library`), drawn from its cache
/// unless it changed or a screen reader is attached
/// (`views/screen_reader.rs`): the meters draw this page again up to 30
/// times a second, and a folder may hold a thousand recordings.
pub(super) fn library(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let read = window.is_a11y_active();
    glass_panel(palette)
        .debug_selector(|| "library-drawer".to_owned())
        .children(view.light.overlay("drawer", palette))
        .flex_1()
        .min_h(px(0.0))
        .child(
            panel_header(say(Key::PanelRecordings), palette)
                .children(view.panels.button(PanelKind::Recordings, cx))
                .child(close_button(
                    "library-close",
                    say(Key::PanelCloseRecordings),
                    palette,
                    window,
                    cx,
                )),
        )
        .children(sources(view, cx))
        .child(screen_reader::cached(
            view.library.clone(),
            StyleRefinement::default().w_full().flex_1().min_h(px(0.0)),
            read,
        ))
}

/// Tallest the recordings of sources are drawn before they scroll: the
/// library keeps the rest of the dock.
const SOURCES_HEIGHT: f32 = 420.0;

/// The recordings of sources, above the library in its dock and in its
/// window; nothing where this build records none.
pub(super) fn sources(view: &ProductionView, cx: &App) -> Option<Stateful<Div>> {
    view.sources.read(cx).is_offered().then(|| {
        div()
            .id("source-recordings-scroll")
            .flex_none()
            .max_h(px(SOURCES_HEIGHT))
            .overflow_y_scroll()
            .pb(px(spacing::S))
            .child(view.sources.clone())
    })
}

/// Render the performance panel.
pub(super) fn performance(
    view: &ProductionView,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    glass_panel(palette)
        .debug_selector(|| "performance-drawer".to_owned())
        .children(view.light.overlay("drawer", palette))
        .flex_1()
        .min_h(px(0.0))
        .child(
            panel_header(say(Key::PanelPerformance), palette)
                .children(view.panels.button(PanelKind::Performance, cx))
                .child(close_button(
                    "performance-close",
                    say(Key::PanelClosePerformance),
                    palette,
                    window,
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
                    say(readout.process_gpu_name),
                    readout.process_gpu.clone(),
                    palette,
                ))
                .child(stat_row(
                    say(Key::PanelMemoryInUse),
                    readout.process_resident.clone(),
                    palette,
                ))
                .child(stat_row(
                    say(Key::PanelMemoryReserved),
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
                .child(stat_lines(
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

/// The cross at the end of a drawer header. Esc does the same.
fn close_button(
    id: &'static str,
    label: &'static str,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> impl IntoElement {
    let button = icon_button(id, IconName::Close, false, palette)
        .aria_keyshortcuts(shown_shortcut(cx, CLOSE).aria)
        .on_click(cx.listener(|view, _, _, cx| view.close_drawer(cx)));
    header_button(button, id, label, palette, window, cx)
}
