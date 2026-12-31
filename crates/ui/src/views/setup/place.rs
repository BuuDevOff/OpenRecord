//! The folder Open Record is installed in (ADR-0469): a field, the
//! system's folder window, where the program will be and the room on that
//! disk. The window only says what the installer answers
//! ([`ProgramSetup::look`]); the step with administrator rights decides.

use gpui::{div, prelude::*, Context, FontWeight, Role, Window};
use openrecord_application::ports::program_setup::PlaceProblem;

use super::SetupView;
use crate::components::{
    button, glass_panel, tab_stop, ButtonKind, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language, Locale};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// The most bytes the field takes: more than the longest folder that is
/// accepted, so that one too long is said and not cut.
pub(super) const FIELD_BYTES: usize = 1024;

const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// Why a folder is refused, and what to choose.
pub(super) fn reason(problem: PlaceProblem) -> Key {
    match problem {
        PlaceProblem::Written => Key::SetupPlaceWritten,
        PlaceProblem::TooLong => Key::SetupPlaceTooLong,
        PlaceProblem::Disk => Key::SetupPlaceDisk,
        PlaceProblem::FileSystem => Key::SetupPlaceFileSystem,
        PlaceProblem::Protected => Key::SetupPlaceProtected,
        PlaceProblem::Link => Key::SetupPlaceLink,
        PlaceProblem::Open => Key::SetupPlaceOpen,
        PlaceProblem::Taken => Key::SetupPlaceTaken,
    }
}

/// `bytes` as a person reads a disk: tenths of a GiB, or whole MiB rounded
/// up below one.
pub(super) fn size(bytes: u64, language: Language) -> String {
    if bytes >= GIB {
        let tenths = bytes / (GIB / 10);
        let mark = if language == Language::French {
            ","
        } else {
            "."
        };
        let count = format!("{}{mark}{}", tenths / 10, tenths % 10);
        fill(Key::PluginsSizeGib, language, &[("count", &count)])
    } else {
        let count = bytes.div_ceil(MIB).to_string();
        fill(Key::PluginsSizeMib, language, &[("count", &count)])
    }
}

impl SetupView {
    /// The field, which tells this view what is written in it.
    pub(super) fn place_field(
        folder: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Entity<TextInput> {
        // In the language of this window, and of the next if it changes.
        let words = |cx: &gpui::App| {
            let language = locale::language(cx);
            [Key::SetupPlaceHint, Key::SetupPlace].map(|key| text(key, language))
        };
        let [hint, name] = words(cx);
        let field = cx.new(|cx| TextInput::plain(hint, name, FIELD_BYTES, cx).with_text(folder));
        cx.observe_global::<Locale>(move |view, cx| {
            let [hint, name] = words(cx);
            view.place
                .update(cx, |field, cx| field.set_labels(hint, name, cx));
        })
        .detach();
        cx.subscribe_in(
            &field,
            window,
            |view, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => view.look_again(cx),
                TextInputEvent::Submitted => view.act(window, cx),
                TextInputEvent::Cancelled => window.remove_window(),
            },
        )
        .detach();
        field
    }

    /// Ask the installer about the folder now written.
    pub(super) fn look_again(&mut self, cx: &mut Context<'_, Self>) {
        self.look = self.setup.look(self.place.read(cx).text());
        self.no_folder_window = false;
        self.mark_field(cx);
        cx.notify();
    }

    fn mark_field(&self, cx: &mut Context<'_, Self>) {
        let state = if self.look.problem.is_some() {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        self.place
            .update(cx, |field, cx| field.set_state(state, cx));
    }

    /// Show `problem`, which the step found, on the folder that was asked.
    pub(super) fn refuse_place(&mut self, problem: PlaceProblem, cx: &mut Context<'_, Self>) {
        self.look.problem = Some(problem);
        self.mark_field(cx);
    }

    /// Whether the disk is known to have too little room.
    fn is_short(&self) -> bool {
        self.look.free.is_some_and(|free| free < self.found.needs)
    }

    /// Whether the folder written cannot be installed in.
    pub(super) fn is_refused(&self) -> bool {
        self.look.problem.is_some() || self.is_short()
    }

    /// Open the system's folder window, and write what is picked there:
    /// the folder with the program's own after it.
    fn browse(cx: &mut Context<'_, Self>) {
        let prompt = text(Key::SetupPlaceChoose, locale::language(cx));
        let picked = pick_path(OpenRequest::folder(prompt), cx);
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            let _ = this.update(cx, |view, cx| match picked {
                Picked::Chosen(folder) => {
                    let look = view.setup.look(&folder.to_string_lossy());
                    view.place
                        .update(cx, |field, cx| field.set_text(&look.folder, cx));
                    view.look_again(cx);
                }
                Picked::Cancelled => {}
                Picked::Failed => {
                    view.no_folder_window = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What is said under the folder, and whether it stops the
    /// installation.
    fn place_note(&self, language: Language) -> (String, bool) {
        let look = &self.look;
        if let Some(problem) = look.problem {
            return (text(reason(problem), language).to_owned(), true);
        }
        if self.no_folder_window {
            return (text(Key::SetupPlaceNoWindow, language).to_owned(), false);
        }
        let needs = size(self.found.needs, language);
        let disk = look.folder.get(..2).unwrap_or_default();
        let Some(free) = look.free else {
            return (
                fill(Key::SetupPlaceNeeds, language, &[("needs", &needs)]),
                false,
            );
        };
        let key = if self.is_short() {
            Key::SetupPlaceShort
        } else {
            Key::SetupPlaceRoom
        };
        let slots = [
            ("needs", needs.as_str()),
            ("free", &size(free, language)),
            ("disk", disk),
        ];
        (fill(key, language, &slots), self.is_short())
    }

    /// The folder: its field, the button of the system's window, where
    /// the program will be, and the room there or why it is refused.
    pub(super) fn place_panel(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let will_be = fill(
            Key::SetupPlaceFinal,
            language,
            &[("folder", &self.look.folder)],
        );
        let (note, stops) = self.place_note(language);
        let browse = button(
            "setup-browse",
            text(Key::SetupPlaceBrowse, language),
            ButtonKind::Secondary,
            false,
            palette,
        )
        .debug_selector(|| "setup-browse".to_owned())
        .on_click(cx.listener(|_, _, _, cx| Self::browse(cx)));
        let line = |id: &'static str, said: String| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .aria_label(said.clone())
                .text_size(px(font_size::LABEL))
                .line_height(px(line_height::LABEL))
                .child(said)
        };
        glass_panel(palette)
            .gap(px(spacing::S))
            .p(px(spacing::L))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::SetupPlace, language)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(
                        div()
                            .debug_selector(|| "setup-place".to_owned())
                            .flex_1()
                            .min_w_0()
                            .child(self.place.clone()),
                    )
                    .child(tab_stop(
                        browse,
                        "setup-browse",
                        radius::MD,
                        palette,
                        window,
                        cx,
                    )),
            )
            .child(
                line("setup-place-final", will_be)
                    .role(Role::Label)
                    .text_color(palette.text_muted),
            )
            .child(
                // Said again by a screen reader when it changes.
                line("setup-place-note", note)
                    .role(Role::Status)
                    .text_color(if stops {
                        palette.error_text
                    } else {
                        palette.text_muted
                    }),
            )
    }
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
