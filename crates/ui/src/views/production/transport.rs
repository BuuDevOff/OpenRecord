//! Transport bar along the bottom of the Production tab (TASK.md 11.6):
//! the output controls, a status line explaining them (with "Show in
//! folder" after a recording), the compact resource readout and the chat
//! toggle.

use gpui::{div, prelude::*, Context, Div, Pixels, Role, SharedString, Stateful};

use super::actions::{aria_shortcut, CHAT_KEYS, PERFORMANCE_KEYS};
use super::controls::{
    self, Availability, Hint, RecordControl, RecordFollowUp, StatusLine, VirtualCameraControl,
    PIPELINE_WIRED, REPLAY_UNWIRED, SCREENSHOT_UNWIRED,
};
use super::surfaces::Drawer;
use super::ProductionView;
use crate::components::{button, ghost_button, glass_panel, stat, ButtonKind};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Width of a percentage figure in the compact readout. The widest one,
/// "100 %", measured 29 px in Segoe UI at 11 px; the rest is room for
/// wider system fonts.
const PERCENT_SLOT: f32 = 36.0;
/// Width of a byte figure in the compact readout. The widest one,
/// "1023 MiB", measured 46 px in Segoe UI at 11 px.
const BYTES_SLOT: f32 = 56.0;
/// Diameter of the dot drawn on the Record button.
const RECORD_DOT: f32 = 8.0;

/// Below this window width the transport bar is compact: the readout
/// keeps CPU and RAM, and GPU and video memory stay in the Performance
/// panel, so every control fits at the minimum window width.
const COMPACT_BELOW: f32 = 1200.0;

/// Whether a window `width` wide gets the compact transport bar.
pub(super) fn is_compact(width: Pixels) -> bool {
    width < px(COMPACT_BELOW)
}

/// Render the transport bar.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    compact: bool,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let go_live = controls::go_live(PIPELINE_WIRED, view.channels.enabled_count());
    let record = RecordControl::from_status(view.record.status.as_ref(), view.record.pending);
    let record_note = view.record.note();
    let follow_up = view.record.follow_up();
    let camera =
        VirtualCameraControl::from_status(view.camera.status.as_ref(), view.camera.pending);
    let line = StatusLine {
        hovered: view.hint,
        camera_error: view.camera.error.as_ref(),
        go_live: &go_live,
        record: &record,
        record_note: record_note.as_ref(),
        follow_up: follow_up.as_ref(),
        camera: &camera,
    };
    let status: SharedString = line.text();
    let follow_up = line
        .shown_follow_up()
        .map(|follow_up| follow_up_button(follow_up.clone(), palette, cx));

    glass_panel(palette)
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(spacing::S))
        .child(output_button(
            button(
                "go-live",
                "Go Live",
                ButtonKind::Primary,
                go_live.is_blocked(),
                palette,
            ),
            "Go Live",
            &go_live,
            Hint::GoLive,
            cx,
        ))
        .child(record_button(&record, palette, cx))
        .child(hairline(palette))
        .child(camera_button(&camera, palette, cx))
        .child(output_button(
            button("replay", "Replay", ButtonKind::Secondary, true, palette),
            "Replay",
            &Availability::blocked(REPLAY_UNWIRED),
            Hint::Replay,
            cx,
        ))
        .child(output_button(
            button(
                "screenshot",
                "Screenshot",
                ButtonKind::Secondary,
                true,
                palette,
            ),
            "Screenshot",
            &Availability::blocked(SCREENSHOT_UNWIRED),
            Hint::Screenshot,
            cx,
        ))
        .child(hairline(palette))
        .child(
            div()
                .id("transport-status")
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .role(Role::Status)
                .aria_label(status.clone())
                .child(status),
        )
        .children(follow_up)
        .child(readout_button(view, palette, compact, cx))
        .child(chat_button(view, palette, cx))
}

/// Accessibility, hover hint and (none yet) action of an output control.
fn output_button(
    element: Stateful<Div>,
    label: &'static str,
    availability: &Availability,
    hint: Hint,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let element = element
        .role(Role::Button)
        .aria_label(label)
        .on_hover(cx.listener(move |view, hovered: &bool, _, cx| view.hover(hint, *hovered, cx)));
    match &availability.reason {
        Some(reason) => element.aria_description(reason.clone()),
        None => element,
    }
}

/// Record, or Stop and the time recorded while a recording runs
/// (ADR-0027). The drawn dot leads the label; it turns square while
/// recording, the usual stop sign.
fn record_button(
    record: &RecordControl,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let mark = div().size(px(RECORD_DOT)).bg(palette.shared.on_accent);
    let mark = if record.action == Some(controls::RecordAction::Stop) {
        mark.rounded(px(1.0))
    } else {
        mark.rounded_full()
    };
    let element = button(
        "record",
        record.label.clone(),
        ButtonKind::Primary,
        record.is_blocked(),
        palette,
    )
    // Reversed so the drawn mark leads the label.
    .flex_row_reverse()
    .child(mark)
    .role(Role::Button)
    .aria_label(record.name)
    .aria_description(record.hint())
    .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
        view.hover(Hint::Record, *hovered, cx);
    }));
    match record.action {
        Some(action) => {
            element.on_click(cx.listener(move |view, _, _, cx| view.run_record(action, cx)))
        }
        None => element,
    }
}

/// What the status area offers after the recorder's sentence: "Show in
/// folder" after a recording, or "Settings" after a start that failed on
/// the recordings folder. A quiet button, so it reads as part of the
/// status rather than as an output control.
fn follow_up_button(
    follow_up: RecordFollowUp,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let id = match follow_up {
        RecordFollowUp::ShowInFolder(_) => "show-in-folder",
        RecordFollowUp::OpenSettings => "recording-settings",
    };
    ghost_button(id, false, false, palette)
        .role(Role::Button)
        .aria_label(follow_up.label())
        .aria_description(follow_up.description())
        .child(follow_up.label())
        .on_click(cx.listener(move |_, _, _, cx| {
            ProductionView::run_follow_up(follow_up.clone(), cx);
        }))
}

fn camera_button(
    camera: &VirtualCameraControl,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let element = button(
        "virtual-camera",
        camera.label,
        camera.kind,
        camera.action.is_none(),
        palette,
    )
    .role(Role::Button)
    .aria_label("Virtual camera")
    .aria_description(camera.hint())
    .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
        view.hover(Hint::VirtualCamera, *hovered, cx);
    }));
    match camera.action {
        Some(action) => {
            element.on_click(cx.listener(move |view, _, _, cx| view.run_camera(action, cx)))
        }
        None => element,
    }
}

/// The compact process readout. It opens the performance panel. A
/// `compact` bar shows CPU and RAM only; the label still reads all four.
fn readout_button(
    view: &ProductionView,
    palette: &Palette,
    compact: bool,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let open = view.surfaces.is_open(Drawer::Performance);
    let readout = &view.readout;
    let gpu = (!compact).then(|| stat("GPU", readout.process_gpu.clone(), PERCENT_SLOT, palette));
    let vram = (!compact).then(|| stat("VRAM", readout.process_vram.clone(), BYTES_SLOT, palette));
    ghost_button("readout", open, false, palette)
        .gap(px(spacing::M))
        .role(Role::Button)
        .aria_label(format!(
            "Open Record uses CPU {}, GPU {}, memory {}, video memory {}. Shows details.",
            readout.process_cpu, readout.process_gpu, readout.process_memory, readout.process_vram
        ))
        .aria_expanded(open)
        .aria_keyshortcuts(aria_shortcut(PERFORMANCE_KEYS))
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Performance, cx)))
        .on_hover(
            cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Readout, *hovered, cx)),
        )
        .child(stat(
            "CPU",
            readout.process_cpu.clone(),
            PERCENT_SLOT,
            palette,
        ))
        .children(gpu)
        .child(stat(
            "RAM",
            readout.process_memory.clone(),
            BYTES_SLOT,
            palette,
        ))
        .children(vram)
}

fn chat_button(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let open = view.surfaces.is_open(Drawer::Chat);
    ghost_button("chat-toggle", open, false, palette)
        .role(Role::Button)
        .aria_label("Chat")
        .aria_expanded(open)
        .aria_keyshortcuts(aria_shortcut(CHAT_KEYS))
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Chat, cx)))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Chat, *hovered, cx)))
        .child("Chat")
}

/// A 1 px vertical separator.
fn hairline(palette: &Palette) -> Div {
    div().flex_none().w(px(1.0)).h(px(20.0)).bg(palette.border)
}
