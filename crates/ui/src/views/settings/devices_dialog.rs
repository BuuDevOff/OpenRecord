//! The audio devices over the mixer (ADR-0361): the panels of the Audio
//! page that say what comes in, what is heard and where the mix goes, in
//! a dialog the mixer opens, in Simple mode too.
//!
//! The dialog holds a [`SettingsView`] of its own on its Audio page and
//! draws three of its panels, so a device is chosen, added and removed
//! the same way in both places. What it reads stops being read when it
//! closes, with the view.

use gpui::{
    div, prelude::*, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseButton, Render, Role, WeakEntity, Window,
};

use super::page::note;
use super::status_pages::routing_service;
use super::{SettingsCategory, SettingsView};
use crate::components::{icon_button, menu_fill, tab_stop, IconName};
use crate::locale::{self, text, Key, Reason};
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{font_size, line_height, px, radius, spacing, ui_scale};

/// Widest the dialog is drawn.
const WIDTH: f32 = 1040.0;
/// Room it keeps from the window's edges.
const MARGIN: f32 = 24.0;
/// From this width on, the sources stand beside the other two panels.
const TWO_COLUMNS: f32 = 820.0;
/// More Tab stops than the dialog can hold: where the search for the next
/// one inside it gives up.
const STOPS: usize = 512;

/// The dialog asks to be closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views) struct CloseDevices;

/// The audio devices, floating over the tab that opened them.
pub(in crate::views) struct AudioDevicesDialog {
    settings: Entity<SettingsView>,
    focus: FocusHandle,
}

impl std::fmt::Debug for AudioDevicesDialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioDevicesDialog").finish_non_exhaustive()
    }
}

impl EventEmitter<CloseDevices> for AudioDevicesDialog {}

impl Focusable for AudioDevicesDialog {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AudioDevicesDialog {
    /// The dialog, reading the devices from its first draw on.
    pub(in crate::views) fn new(cx: &mut Context<'_, Self>) -> Self {
        let settings = cx.new(|cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(SettingsCategory::Audio, cx);
            view
        });
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        Self {
            settings,
            focus: cx.focus_handle(),
        }
    }

    /// The view whose panels it draws.
    #[cfg(test)]
    pub(in crate::views) fn settings(&self) -> &Entity<SettingsView> {
        &self.settings
    }

    /// Escape closes the dialog, and Tab stays in it.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match keystroke.key.as_str() {
            "escape" => cx.emit(CloseDevices),
            "tab" => {
                for _ in 0..STOPS {
                    if modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    let inside = self.focus.contains_focused(window, cx);
                    if inside && !self.focus.is_focused(window) {
                        break;
                    }
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl SettingsView {
    /// The panels of the audio devices alone, in one or two columns.
    fn devices_alone(
        &mut self,
        two_columns: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        self.visible_focus = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten();
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let services = cx.try_global::<UiServices>().cloned();
        if let Err(reason) = routing_service(services.as_ref(), language) {
            let said = Reason::from(reason).said_in(language);
            return note(said, &palette).into_any_element();
        }
        self.follow_audio_routing(cx);
        if self.audio_summary.document().is_none() {
            self.read_audio_routing(cx);
        }
        let Some(document) = self.audio_summary.document().cloned() else {
            return note(text(Key::AudioSourcesReading, language), &palette).into_any_element();
        };
        let column = || div().flex().flex_col().gap(px(spacing::L)).min_w_0();
        let sources = column().child(self.inputs_panel(&document, &palette, cx));
        let others = column()
            .child(self.monitor_panel(&document, &palette, cx))
            .child(self.outputs_panel(&document, &palette, cx));
        if two_columns {
            div()
                .flex()
                .items_start()
                .gap(px(spacing::L))
                .child(sources.flex_1())
                .child(others.flex_1())
                .into_any_element()
        } else {
            column().child(sources).child(others).into_any_element()
        }
    }
}

impl Render for AudioDevicesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let said = |key| text(key, language);
        let room = window.viewport_size().width;
        let width = (f32::from(room) / ui_scale() - 2.0 * MARGIN).min(WIDTH);
        let content = self.settings.update(cx, |view, cx| {
            view.devices_alone(width >= TWO_COLUMNS, window, cx)
        });
        let close = icon_button("audio-devices-close", IconName::Close, false, &palette)
            .role(Role::Button)
            .aria_label(said(Key::AudioDevicesDialogClose))
            .debug_selector(|| "audio-devices-close".to_owned())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseDevices)));
        let close = tab_stop(
            close,
            "audio-devices-close",
            radius::SM,
            &palette,
            window,
            cx,
        );
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::M))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(font_size::TITLE))
                            .line_height(px(line_height::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(said(Key::AudioDevicesDialogTitle)),
                    )
                    .child(note(said(Key::AudioDevicesDialogCaption), &palette)),
            )
            .child(close);
        let panel = div()
            .id("audio-devices")
            .debug_selector(|| "audio-devices".to_owned())
            .role(Role::Dialog)
            .aria_label(said(Key::AudioDevicesDialogTitle))
            .track_focus(&self.focus)
            .occlude()
            // A press on the dialog neither closes it nor takes the focus
            // back to the tab behind.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .w(px(width))
            .max_h_full()
            .p(px(spacing::L))
            .rounded(px(radius::LG))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .text_color(palette.text)
            .child(header)
            .child(
                div()
                    .id("audio-devices-body")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(content),
            );
        div()
            .id("audio-devices-backdrop")
            .absolute()
            .inset_0()
            .p(px(MARGIN))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(CloseDevices);
                }),
            )
            .child(panel)
    }
}

#[cfg(test)]
#[path = "devices_dialog_tests.rs"]
mod tests;
