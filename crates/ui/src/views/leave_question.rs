//! The question asked before Open Record closes while it records or streams
//! (ADR-0489), whatever asked it to: the window's button, the keys of the
//! system, Quit in the notification area or in the Dock.
//!
//! It is drawn by the app, the same on every system and in the language of
//! the interface. Keep running has the focus first, so a held Enter ends
//! nothing; Escape answers it too, and a press beside the question answers
//! nothing. One question at a time.

use gpui::{
    div, prelude::*, App, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Render,
    Role, Window,
};

use super::production::yet_to_see;
use crate::components::{button, focus_ring, menu_fill, ButtonKind};
use crate::locale::{self, fill, text, Key};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Widest the question is drawn.
const WIDTH: f32 = 420.0;
/// Room it keeps from the window's edges.
const MARGIN: f32 = 24.0;

/// The question, drawn over every tab while it is asked.
pub(crate) struct LeaveQuestion {
    asked: bool,
    /// It took the focus, once it was drawn.
    placed: bool,
    focus: FocusHandle,
    /// Keep running, then End and close.
    stops: [FocusHandle; 2],
    /// What had the focus when it was asked.
    before: Option<FocusHandle>,
}

impl std::fmt::Debug for LeaveQuestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeaveQuestion")
            .field("asked", &self.asked)
            .finish_non_exhaustive()
    }
}

/// Whether something records or streams.
pub(crate) fn on_air(cx: &App) -> bool {
    cx.try_global::<UiServices>()
        .is_some_and(UiServices::on_air)
}

impl LeaveQuestion {
    pub(crate) fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            asked: false,
            placed: false,
            focus: cx.focus_handle(),
            stops: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            before: None,
        }
    }

    /// Ask, in `window`. Does nothing while it is asked already.
    pub(crate) fn ask(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.asked {
            return;
        }
        self.asked = true;
        self.placed = false;
        self.before = window.focused(cx);
        cx.notify();
    }

    /// Whether the question is open and holds the focus.
    pub(super) fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.asked && self.focus.contains_focused(window, cx)
    }

    fn keep(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.asked = false;
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    /// Escape keeps running, and Tab stays in the question.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.keep(window, cx),
            "tab" => {
                let next = usize::from(self.stops[0].is_focused(window));
                window.focus(&self.stops[next], cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn buttons(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let choice = |id: &'static str, label, kind, stop: &FocusHandle| {
            button(id, text(label, language), kind, false, palette)
                .relative()
                .track_focus(stop)
                .when(
                    stop.is_focused(window) && window.last_input_was_keyboard(),
                    |button| button.child(focus_ring(radius::SM, 1.0, palette)),
                )
                .debug_selector(move || id.to_owned())
        };
        let [keep, end] = &self.stops;
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(spacing::S))
            .child(
                choice("leave-keep", Key::QuitAskKeep, ButtonKind::Secondary, keep)
                    .on_click(cx.listener(|this, _, window, cx| this.keep(window, cx))),
            )
            .child(
                choice("leave-end", Key::QuitAskEnd, ButtonKind::Danger, end)
                    // As the window's own button does off air: the outputs
                    // are finished once it is closed.
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}

impl Render for LeaveQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if !self.asked {
            return div().into_any_element();
        }
        if !self.placed {
            self.placed = true;
            let keep = self.stops[0].clone();
            window.defer(cx, move |window, cx| window.focus(&keep, cx));
        }
        let language = locale::language(cx);
        let title = text(Key::QuitAskTitle, language);
        let mut body = text(Key::QuitAskBody, language).to_owned();
        // Closing plays out nothing of what Instant Delay holds.
        if let Some(left) = cx.try_global::<UiServices>().and_then(yet_to_see) {
            body.push(' ');
            body.push_str(&fill(Key::GoLiveCutBody, language, &[("left", &left)]));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let panel = div()
            .id("leave-question")
            .debug_selector(|| "leave-question".to_owned())
            .role(Role::Dialog)
            .aria_label(format!("{title} {body}"))
            .track_focus(&self.focus)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .gap(px(spacing::L))
            .w_full()
            .max_w(px(WIDTH))
            .p(px(spacing::XL))
            .rounded(px(radius::LG))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .text_color(palette.text)
            .child(
                div()
                    .text_size(px(font_size::HEADING))
                    .line_height(px(line_height::HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .line_height(px(line_height::BODY))
                    .text_color(palette.text_muted)
                    .child(body),
            )
            .child(self.buttons(&palette, window, cx));
        div()
            .id("leave-question-backdrop")
            .absolute()
            .inset_0()
            .p(px(MARGIN))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.45))
            // The question waits for an answer.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
            .into_any_element()
    }
}
