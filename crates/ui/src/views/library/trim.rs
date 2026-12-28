//! Keep one part of a video (`TASK.md` 18.4b, ADR-0390, ADR-0405): Start
//! here and End here take the position of the player. Save this part writes
//! a new file beside the first, which stays as it is, from the keyframe
//! before the start; Save the exact part starts on the very frame. When that
//! cannot be, the first way is offered.

use std::path::Path;
use std::time::Duration;

use gpui::{div, prelude::*, Context, Div, FocusHandle, Role, SharedString, Window};

use super::tall::TallStops;
use super::{reachable, LibraryTab};
use crate::components::{ghost_button, tooltip};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};
use crate::views::production::library::cut::Keep;
use crate::views::production::library::model::{clock, Allowed};
use crate::views::production::library::LibraryView;

/// The part chosen of the file shown.
#[derive(Debug)]
pub(super) struct Trim {
    start: Option<Duration>,
    end: Option<Duration>,
    start_stop: FocusHandle,
    end_stop: FocusHandle,
    save_stop: FocusHandle,
    exact_stop: FocusHandle,
    pub(super) offer_stop: FocusHandle,
    pub(super) tall: TallStops,
}

/// A button of the row: what it is called, says and may do.
pub(super) struct Step {
    pub(super) id: &'static str,
    /// The tooltip's.
    pub(super) tip: &'static str,
    pub(super) label: Key,
    pub(super) hint: Key,
    pub(super) allowed: Allowed,
}

impl Trim {
    pub(super) fn new(stop: impl Fn() -> FocusHandle) -> Self {
        Self {
            start: None,
            end: None,
            start_stop: stop(),
            end_stop: stop(),
            save_stop: stop(),
            exact_stop: stop(),
            offer_stop: stop(),
            tall: TallStops::new(stop),
        }
    }

    /// Another file is shown.
    pub(super) fn forget(&mut self) {
        self.start = None;
        self.end = None;
    }

    /// The part, in a file `length` long.
    pub(super) fn part(&self, length: Duration) -> (Duration, Duration) {
        (
            self.start.unwrap_or_default(),
            self.end.unwrap_or(length).min(length),
        )
    }

    /// Whether the part can be saved, as far as the choice goes.
    pub(super) fn chosen(&self, length: Duration) -> Allowed {
        let (start, end) = self.part(length);
        if self.start.is_none() && self.end.is_none() {
            Allowed::No(Key::LibraryTrimNothing)
        } else if start >= end {
            Allowed::No(Key::LibraryTrimBackwards)
        } else {
            Allowed::Yes
        }
    }
}

impl LibraryTab {
    /// The controls for the file at `path`, when a part of it can be kept.
    pub(super) fn trim_row(
        &self,
        path: &Path,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let list = self.list.read(cx);
        let ready = list.cut(path)?;
        let cutting = list.is_cutting(path);
        if let Some(row) = self.tall_row(path, ready, language, palette, window, cx) {
            return Some(row);
        }
        let length = self.clip.read(cx).length();
        let (start, end) = self.trim.part(length);
        let said: SharedString = if cutting {
            text(Key::LibraryTrimSaving, language).into()
        } else {
            let part = [("start", &*clock(start)), ("end", &*clock(end))];
            fill(Key::LibraryTrimPart, language, &part).into()
        };
        let shown = &*window;
        let mark = |id: &'static str, label, focus, first: bool| {
            let label = text(label, language);
            reachable(
                ghost_button(id, false, cutting, palette)
                    .role(Role::Button)
                    .aria_label(label)
                    .child(label),
                focus,
                palette,
                shown,
            )
            .when(!cutting, |button| {
                button.on_click(cx.listener(move |tab, _, _, cx| {
                    let at = tab.clip.read(cx).position();
                    if first {
                        tab.trim.start = Some(at);
                    } else {
                        tab.trim.end = Some(at);
                    }
                    tab.list.update(cx, |list, _| list.drop_offer());
                    cx.notify();
                }))
            })
            .debug_selector(move || id.to_owned())
        };
        let begins = mark(
            "library-trim-start",
            Key::LibraryTrimStart,
            &self.trim.start_stop,
            true,
        );
        let ends = mark(
            "library-trim-end",
            Key::LibraryTrimEnd,
            &self.trim.end_stop,
            false,
        );
        let allowed = match self.trim.chosen(length) {
            Allowed::Yes => ready,
            no @ Allowed::No(_) => no,
        };
        let save = self.save_button(cutting, allowed, language, palette, window, cx);
        // While a part is saved, the only thing to do is cancel it.
        let exact = (!cutting).then(|| self.exact_button(allowed, language, palette, window, cx));
        let tall = (!cutting).then(|| self.tall_button(ready, language, palette, window, cx));
        let offer = self.offer_row(path, ready, language, palette, window, cx);
        let row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::XS))
            .child(begins)
            .child(ends)
            .child(
                div()
                    .id("library-trim-part")
                    .role(Role::Status)
                    .aria_label(said.clone())
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(said),
            )
            .child(save)
            .children(exact)
            .children(tall);
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(spacing::XS))
                .child(row)
                .children(offer),
        )
    }

    /// Save the exact part.
    fn exact_button(
        &self,
        allowed: Allowed,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<Div> {
        let step = Step {
            id: "library-trim-exact",
            tip: "library-trim-exact-tip",
            label: Key::LibraryTrimExact,
            hint: Key::LibraryTrimExactHint,
            allowed: if LibraryView::encodes_again(cx) {
                allowed
            } else {
                Allowed::No(Key::LibraryEditsUnavailable)
            },
        };
        let focus = &self.trim.exact_stop;
        Self::step_button(
            &step,
            focus,
            (language, palette),
            window,
            cx,
            |tab, _, cx| {
                tab.save_part(Keep::Exactly, cx);
            },
        )
    }

    /// The button of `step`, which does `act`; disabled, it says why.
    pub(super) fn step_button(
        step: &Step,
        focus: &FocusHandle,
        (language, palette): (Language, &Palette),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<'_, Self>) + 'static,
    ) -> gpui::Stateful<Div> {
        let id = step.id;
        let label = text(step.label, language);
        let hint = text(step.allowed.reason().unwrap_or(step.hint), language);
        let disabled = step.allowed != Allowed::Yes;
        let button = reachable(
            ghost_button(id, false, disabled, palette)
                .role(Role::Button)
                .aria_label(label)
                .aria_description(hint)
                .child(label),
            focus,
            palette,
            window,
        )
        .when(!disabled, |button| {
            button.on_click(cx.listener(move |tab, _, window, cx| act(tab, window, cx)))
        })
        .debug_selector(move || id.to_owned());
        tooltip(button, step.tip, hint, focus, palette, window, cx)
    }

    /// After a part that could not be exact: the same one from a keyframe.
    fn offer_row(
        &self,
        path: &Path,
        ready: Allowed,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let part = self.list.read(cx).offered(path)?;
        let said = text(Key::LibraryTrimOffer, language);
        let label = text(Key::LibraryTrimOfferSave, language);
        let disabled = ready != Allowed::Yes;
        let path = path.to_path_buf();
        let button = reachable(
            ghost_button("library-trim-offer", false, disabled, palette)
                .role(Role::Button)
                .aria_label(label)
                .aria_description(said)
                .child(label),
            &self.trim.offer_stop,
            palette,
            window,
        )
        .when(!disabled, |button| {
            button.on_click(cx.listener(move |tab, _, _, cx| {
                tab.list.update(cx, |list, cx| {
                    list.save_part(path.clone(), part, Keep::FromKeyframe, cx);
                });
            }))
        })
        .debug_selector(|| "library-trim-offer".to_owned());
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(spacing::XS))
                .child(
                    div()
                        .id("library-trim-offer-says")
                        .role(Role::Alert)
                        .aria_label(said)
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text)
                        .child(said),
                )
                .child(button),
        )
    }

    /// Save this part, or Cancel while it is being saved.
    fn save_button(
        &self,
        cutting: bool,
        allowed: Allowed,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<Div> {
        let label = text(
            if cutting {
                Key::LibraryCancel
            } else {
                Key::LibraryTrimSave
            },
            language,
        );
        let disabled = !cutting && allowed != Allowed::Yes;
        let hint = text(
            allowed.reason().unwrap_or(Key::LibraryTrimSaveHint),
            language,
        );
        let button = reachable(
            ghost_button("library-trim-save", false, disabled, palette)
                .role(Role::Button)
                .aria_label(label)
                .aria_description(hint)
                .child(label),
            &self.trim.save_stop,
            palette,
            window,
        )
        .when(!disabled, |button| {
            button.on_click(cx.listener(move |tab, _, _, cx| {
                if cutting {
                    tab.list.update(cx, LibraryView::cancel_step);
                } else {
                    tab.save_part(Keep::FromKeyframe, cx);
                }
            }))
        })
        .debug_selector(|| "library-trim-save".to_owned());
        tooltip(
            button,
            "library-trim-save-tip",
            hint,
            &self.trim.save_stop,
            palette,
            window,
            cx,
        )
    }

    fn save_part(&mut self, keep: Keep, cx: &mut Context<'_, Self>) {
        let length = self.clip.read(cx).length();
        let part = self.trim.part(length);
        self.list.update(cx, |list, cx| {
            if let Some(file) = list.chosen() {
                list.save_part(file.path, part, keep, cx);
            }
        });
    }
}
