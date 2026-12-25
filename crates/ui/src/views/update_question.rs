//! The question at the start of Open Record (ADR-0363): a newer version is
//! available, install it now? Yes updates as the notice's Update button
//! does; No, Escape included, keeps the running version until the next
//! start. A press beside the dialog answers nothing.

use gpui::{
    div, prelude::*, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    Render, Role, Window,
};

use super::update::UpdateView;
use crate::components::{button, focus_ring, menu_fill, ButtonKind};
use crate::locale::{self, fill, text, Key};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Widest the dialog is drawn.
const WIDTH: f32 = 460.0;
/// Room it keeps from the window's edges.
const MARGIN: f32 = 24.0;

/// The question, drawn over the tab while `update` asks it.
pub(crate) struct UpdateQuestion {
    update: Entity<UpdateView>,
    focus: FocusHandle,
    /// What's new, No and Yes, in their Tab order.
    stops: [FocusHandle; 3],
    /// Whether it took the focus as it opened.
    placed: bool,
}

impl std::fmt::Debug for UpdateQuestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateQuestion").finish_non_exhaustive()
    }
}

impl UpdateQuestion {
    pub(crate) fn new(update: Entity<UpdateView>, cx: &mut Context<'_, Self>) -> Self {
        cx.observe(&update, |_, _, cx| cx.notify()).detach();
        Self {
            update,
            focus: cx.focus_handle(),
            stops: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            placed: false,
        }
    }

    /// Whether the question is open and holds the focus.
    pub(crate) fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.update.read(cx).asking() && self.focus.contains_focused(window, cx)
    }

    fn answer(&mut self, yes: bool, cx: &mut Context<'_, Self>) {
        self.update.update(cx, |update, cx| update.answer(yes, cx));
    }

    /// What's new on the left, then No and the Yes labelled `yes`.
    fn buttons(
        &self,
        yes: Key,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let [notes, no, now] = &self.stops;
        let choice = |id: &'static str, label, kind, stop: &FocusHandle| {
            // Tab is the dialog's own: it stays inside.
            button(id, text(label, language), kind, false, palette)
                .relative()
                .track_focus(stop)
                .when(
                    stop.is_focused(window) && window.last_input_was_keyboard(),
                    |button| button.child(focus_ring(radius::SM, 1.0, palette)),
                )
                .debug_selector(move || id.to_owned())
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(spacing::S))
            .child(
                choice(
                    "update-ask-notes",
                    Key::UpdateWhatsNew,
                    ButtonKind::Quiet,
                    notes,
                )
                .aria_label(text(Key::UpdateNotesName, language))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update.update(cx, |update, cx| update.open_page(cx));
                })),
            )
            .child(div().flex_1())
            .child(
                choice("update-ask-no", Key::UpdateNo, ButtonKind::Secondary, no)
                    .on_click(cx.listener(|this, _, _, cx| this.answer(false, cx))),
            )
            .child(
                choice("update-ask-yes", yes, ButtonKind::Primary, now)
                    .on_click(cx.listener(|this, _, _, cx| this.answer(true, cx))),
            )
    }

    /// Escape answers No, and Tab stays in the dialog.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.answer(false, cx),
            "tab" => {
                let at = self.stops.iter().position(|stop| stop.is_focused(window));
                let last = self.stops.len() - 1;
                let next = match (at, modifiers.shift) {
                    (None | Some(0), true) => last,
                    (Some(at), true) => at - 1,
                    (Some(at), false) if at < last => at + 1,
                    (_, false) => 0,
                };
                window.focus(&self.stops[next], cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for UpdateQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let view = self.update.read(cx);
        let version = view
            .asking()
            .then(|| {
                view.state()
                    .update()
                    .map(|update| update.version.to_string())
            })
            .flatten();
        let Some(version) = version else {
            self.placed = false;
            return div().into_any_element();
        };
        let installs = view.installs_here(cx);
        if !self.placed {
            self.placed = true;
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let current = cx
            .try_global::<UiServices>()
            .map_or_else(String::new, |services| services.updates.version.clone());
        let title = fill(Key::UpdateAskTitle, language, &[("version", &version)]);
        let (body, yes) = if installs {
            (Key::UpdateAskInstall, Key::UpdateYesInstall)
        } else {
            (Key::UpdateAskDownload, Key::UpdateYesDownload)
        };
        let body = fill(body, language, &[("current", &current)]);
        let buttons = self.buttons(yes, &palette, window, cx);
        let panel = div()
            .id("update-question")
            .debug_selector(|| "update-question".to_owned())
            .role(Role::Dialog)
            .aria_label(format!("{title}. {body}"))
            .track_focus(&self.focus)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .gap(px(spacing::M))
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
                    .text_size(px(font_size::TITLE))
                    .line_height(px(line_height::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_color(palette.text_muted).child(body))
            .child(div().pt(px(spacing::S)).child(buttons));
        div()
            .id("update-question-backdrop")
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
