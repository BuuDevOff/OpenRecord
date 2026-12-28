//! A vertical version of a video (`TASK.md` 18.4c, ADR-0406): Vertical
//! version lays the frame over the picture ([`super::framing`]), and Save
//! the vertical version writes what it shows, of the part chosen or of the
//! whole video, to a new file.

use std::path::Path;
use std::time::Duration;

use gpui::{div, prelude::*, Context, Div, FocusHandle, Role, Window};

use super::framing::can_frame;
use super::trim::Step;
use super::LibraryTab;
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};
use crate::views::production::library::cut::Keep;
use crate::views::production::library::model::Allowed;
use crate::views::production::library::LibraryView;

/// The controls of the vertical version.
#[derive(Debug)]
pub(super) struct TallStops {
    pub(super) open: FocusHandle,
    save: FocusHandle,
    cancel: FocusHandle,
}

impl TallStops {
    pub(super) fn new(stop: impl Fn() -> FocusHandle) -> Self {
        Self {
            open: stop(),
            save: stop(),
            cancel: stop(),
        }
    }
}

impl LibraryTab {
    /// Vertical version: `ready` says whether a file can be written now.
    pub(super) fn tall_button(
        &self,
        ready: Allowed,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<Div> {
        let allowed = match self.clip.read(cx).picture_size() {
            _ if !LibraryView::encodes_again(cx) => Allowed::No(Key::LibraryEditsUnavailable),
            _ if ready != Allowed::Yes => ready,
            None => Allowed::No(Key::LibraryTallNoPicture),
            Some(picture) if !can_frame(picture) => Allowed::No(Key::LibraryTallAlready),
            Some(_) => Allowed::Yes,
        };
        let step = Step {
            id: "library-tall-open",
            tip: "library-tall-open-tip",
            label: Key::LibraryTall,
            hint: Key::LibraryTallHint,
            allowed,
        };
        let focus = &self.trim.tall.open;
        Self::step_button(
            &step,
            focus,
            (language, palette),
            window,
            cx,
            |tab, window, cx| {
                tab.clip.update(cx, |clip, cx| clip.frame(true, window, cx));
                cx.notify();
            },
        )
    }

    /// What stands in the place of the part's controls while the frame of
    /// the file at `path` is moved.
    pub(super) fn tall_row(
        &self,
        path: &Path,
        ready: Allowed,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        self.clip.read(cx).framing()?;
        let part = self.tall_part(self.clip.read(cx).length());
        let save = Step {
            id: "library-tall-save",
            tip: "library-tall-save-tip",
            label: Key::LibraryTallSave,
            hint: Key::LibraryTallSaveHint,
            allowed: match (ready, part) {
                (Allowed::Yes, None) => Allowed::No(Key::LibraryTrimBackwards),
                (ready, _) => ready,
            },
        };
        let path = path.to_path_buf();
        let stops = &self.trim.tall;
        let colors = (language, palette);
        let save = Self::step_button(
            &save,
            &stops.save,
            colors,
            window,
            cx,
            move |tab, window, cx| {
                let frame = tab.clip.read(cx).framing();
                if let Some((part, frame)) = part.zip(frame) {
                    tab.list.update(cx, |list, cx| {
                        list.save_part(path.clone(), part, Keep::Tall(frame), cx);
                    });
                    tab.stop_framing(window, cx);
                }
            },
        );
        let cancel = Step {
            id: "library-tall-cancel",
            tip: "library-tall-cancel-tip",
            label: Key::LibraryCancel,
            hint: Key::LibraryTallCancelHint,
            allowed: Allowed::Yes,
        };
        let cancel = Self::step_button(
            &cancel,
            &stops.cancel,
            colors,
            window,
            cx,
            Self::stop_framing,
        );
        let said = text(Key::LibraryTallMove, language);
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(spacing::XS))
                .child(
                    div()
                        .id("library-tall-says")
                        .role(Role::Status)
                        .aria_label(said)
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_muted)
                        .child(said),
                )
                .child(save)
                .child(cancel),
        )
    }

    /// Take the frame away, and go back to the button that laid it.
    fn stop_framing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.clip
            .update(cx, |clip, cx| clip.frame(false, window, cx));
        window.focus(&self.trim.tall.open, cx);
        cx.notify();
    }

    /// The frame is on the picture: take it away. Returns `false` when there
    /// was none.
    pub(super) fn drop_frame(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let framed = self.clip.read(cx).framing().is_some();
        if framed {
            self.stop_framing(window, cx);
        }
        framed
    }

    /// The part chosen, or the whole video, `length` long as far as is
    /// known, when none is; `None` when its end is not after its start.
    fn tall_part(&self, length: Duration) -> Option<(Duration, Duration)> {
        match self.trim.chosen(length) {
            Allowed::Yes => Some(self.trim.part(length)),
            Allowed::No(Key::LibraryTrimNothing) => {
                // The length said may stop before the last picture.
                Some((Duration::ZERO, length + Duration::from_secs(1)))
            }
            Allowed::No(_) => None,
        }
    }
}
