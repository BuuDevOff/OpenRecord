//! The dialog of an update (ADR-0363, ADR-0376), drawn like the installer:
//! the studio in small, and beside it what happens. At the start of Open
//! Record it asks: a newer version is available, install it now? Yes updates
//! as the notice's Update button does; No, Escape included, keeps the
//! running version until the next start. It then shows how far the download
//! is, and why it failed. Hide leaves a download to the notice. A press
//! beside the dialog answers nothing.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnyElement, App, Context, Entity,
    FocusHandle, FontWeight, KeyDownEvent, MouseButton, Render, Role, SharedString, Window,
};

use super::update::{share, UpdateState, UpdateView};
use crate::components::{
    button, focus_ring, icon, menu_fill, mini_studio, progress, steps, studio_tour, ButtonKind,
    IconName,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, icon_size, line_height, px, radius, spacing};

/// Widest the dialog is drawn, and its least height.
const WIDTH: f32 = 780.0;
const HEIGHT: f32 = 330.0;
/// Room it keeps from the window's edges.
const MARGIN: f32 = 24.0;
/// Width of the half with the studio in small, and of that drawing.
const HERO: f32 = 312.0;
const STUDIO: f32 = 264.0;
/// The narrowest window that has room for that half.
const HERO_ROOM: f32 = 760.0;

/// What the dialog is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Asking,
    Downloading,
    Failed,
}

/// The dialog, drawn over the tab while `update` is in it.
pub(crate) struct UpdateQuestion {
    update: Entity<UpdateView>,
    focus: FocusHandle,
    /// What's new, the button that leaves and the one that goes on, in
    /// their Tab order.
    stops: [FocusHandle; 3],
    /// The phase it took the focus for.
    placed: Option<Phase>,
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
            placed: None,
        }
    }

    /// Whether the question is open and holds the focus.
    pub(crate) fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.update.read(cx).in_dialog() && self.focus.contains_focused(window, cx)
    }

    fn phase(&self, cx: &App) -> Option<Phase> {
        let update = self.update.read(cx);
        if update.asking() {
            return Some(Phase::Asking);
        }
        match update.state() {
            _ if !update.in_dialog() => None,
            UpdateState::Installing(_) => Some(Phase::Downloading),
            UpdateState::InstallFailed { .. } => Some(Phase::Failed),
            _ => None,
        }
    }

    /// What's new on the left, then what leaves and what goes on.
    fn buttons(
        &self,
        phase: Phase,
        installs: bool,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let [notes, leave, go] = &self.stops;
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
        let (leaves, goes) = match phase {
            Phase::Asking if installs => (Key::UpdateNo, Some(Key::UpdateYesInstall)),
            Phase::Asking => (Key::UpdateNo, Some(Key::UpdateYesDownload)),
            Phase::Downloading => (Key::UpdateHide, None),
            Phase::Failed => (Key::SetupActionClose, Some(Key::SetupActionRetry)),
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
                choice("update-ask-no", leaves, ButtonKind::Secondary, leave)
                    .on_click(cx.listener(|this, _, _, cx| this.leave(cx))),
            )
            .children(goes.map(|goes| {
                choice("update-ask-yes", goes, ButtonKind::Primary, go).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.update.update(cx, |update, cx| match phase {
                            Phase::Asking => update.answer(true, cx),
                            _ => update.update_now(cx),
                        });
                    },
                ))
            }))
    }

    fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.update.update(cx, UpdateView::leave_dialog);
    }

    /// Escape leaves, and Tab stays in the dialog.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.leave(cx),
            "tab" => {
                // Nothing goes on while it downloads.
                let last = if self.phase(cx) == Some(Phase::Downloading) {
                    1
                } else {
                    2
                };
                let at = self.stops[..=last]
                    .iter()
                    .position(|stop| stop.is_focused(window));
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

    /// The heading, and the sentence under it.
    fn said(
        phase: Phase,
        update: &UpdateView,
        installs: bool,
        version: &str,
        language: Language,
    ) -> (String, SharedString) {
        let say = |key: Key| text(key, language);
        match (phase, update.state()) {
            (Phase::Failed, UpdateState::InstallFailed { reason, .. }) => (
                say(Key::UpdateFailedTitle).to_owned(),
                first_capital(reason).into(),
            ),
            (Phase::Downloading, _) => (
                fill(Key::UpdateDownloadTitle, language, &[("version", version)]),
                say(if cfg!(target_os = "macos") {
                    Key::UpdateDownloadDiskImageHelp
                } else {
                    Key::UpdateDownloadHelp
                })
                .into(),
            ),
            _ => {
                let body = match installs {
                    true if cfg!(target_os = "macos") => Key::UpdateAskDiskImage,
                    true => Key::UpdateAskInstall,
                    false => Key::UpdateAskDownload,
                };
                let title = fill(Key::UpdateAskTitle, language, &[("version", version)]);
                (title, say(body).into())
            }
        }
    }
}

/// `text` with a capital: a reason is written to follow a colon.
fn first_capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// The version that runs, and the one that would take its place.
fn versions(current: &str, next: &str, palette: &Palette) -> impl IntoElement {
    let chip = |version: &str| {
        div()
            .px(px(spacing::M))
            .py(px(spacing::XS))
            .rounded_full()
            .border_1()
            .child(version.to_owned())
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(spacing::S))
        .child(
            chip(current)
                .border_color(palette.border)
                .text_color(palette.text_muted),
        )
        .child(icon(IconName::Chevron, icon_size::MD, palette.text_muted))
        .child(
            chip(next)
                .border_color(palette.shared.accent)
                .text_color(palette.accent_text)
                .font_weight(FontWeight::MEDIUM),
        )
}

/// The half with the studio in small, whose parts light up while it
/// downloads.
fn hero(phase: Phase, palette: &Palette) -> impl IntoElement {
    let studio: AnyElement = if phase == Phase::Downloading {
        studio_tour("update-studio", palette, STUDIO).into_any_element()
    } else {
        mini_studio("update-studio", palette, STUDIO, None).into_any_element()
    };
    let [violet, indigo] = palette.lights;
    div()
        .flex_none()
        .w(px(HERO))
        .flex()
        .items_center()
        .justify_center()
        .rounded_l(px(radius::LG))
        .bg(linear_gradient(
            160.0,
            linear_color_stop(violet, 0.0),
            linear_color_stop(indigo, 1.0),
        ))
        .child(studio)
}

/// How far the download is, as a bar and in words.
fn downloaded(thousandths: Option<u64>, palette: &Palette, language: Language) -> impl IntoElement {
    let percent = thousandths.map(|share| {
        fill(
            Key::UpdatePercent,
            language,
            &[("percent", &(share / 10).to_string())],
        )
    });
    div()
        .flex()
        .items_center()
        .gap(px(spacing::M))
        .child(div().flex_1().min_w_0().child(progress(
            "update-progress",
            thousandths.map(share),
            palette,
        )))
        .children(percent.map(|percent| {
            // As wide at 5 as at 100: the bar keeps its length.
            div()
                .flex_none()
                .w(px(48.0))
                .text_right()
                .text_color(palette.text_muted)
                .child(percent)
        }))
}

/// The steps of an update: the installer goes on with the next ones.
fn at_download(palette: &Palette, language: Language) -> impl IntoElement {
    let names = [
        Key::UpdateStepDownload,
        Key::SetupStepInstall,
        Key::SetupStepReady,
    ]
    .map(|key| text(key, language));
    steps(&names, 0, names[0].to_owned(), palette)
}

impl Render for UpdateQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let view = self.update.read(cx);
        let version = view
            .state()
            .update()
            .map(|update| update.version.to_string());
        let Some((phase, version)) = self.phase(cx).zip(version) else {
            self.placed = None;
            return div().into_any_element();
        };
        let installs = view.installs_here(cx);
        let language = locale::language(cx);
        let (title, body) = Self::said(phase, view, installs, &version, language);
        let share = view.downloaded();
        if self.placed != Some(phase) {
            // The button that had the focus may be gone.
            self.placed = Some(phase);
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let current = cx
            .try_global::<UiServices>()
            .map_or_else(String::new, |services| services.updates.version.clone());
        let buttons = self.buttons(phase, installs, &palette, window, cx);
        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(spacing::L))
            .p(px(spacing::XL))
            .when(phase != Phase::Asking, |content| {
                content.child(at_download(&palette, language))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XS))
                    .child(
                        div()
                            .text_size(px(font_size::HEADING))
                            .line_height(px(line_height::HEADING))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .line_height(px(line_height::BODY))
                            .text_color(palette.text_muted)
                            .child(body.clone()),
                    ),
            )
            .when(phase == Phase::Asking, |content| {
                content.child(versions(&current, &version, &palette))
            })
            .when(phase == Phase::Downloading, |content| {
                content.child(downloaded(share, &palette, language))
            })
            .child(div().flex_1())
            .child(buttons);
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
            .w_full()
            .max_w(px(WIDTH))
            .min_h(px(HEIGHT))
            .rounded(px(radius::LG))
            .bg(menu_fill(&palette))
            .border_1()
            .border_color(palette.border)
            .text_color(palette.text)
            .when(window.viewport_size().width >= px(HERO_ROOM), |panel| {
                panel.child(hero(phase, &palette))
            })
            .child(content);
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
