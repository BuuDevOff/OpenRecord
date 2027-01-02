//! The ring file's folder on the Instant Delay page (`TASK.md` 17.3e,
//! ADR-0242): where a running delay keeps the stream, chosen by the user
//! or the default in Open Record's cache folder, with the free space on
//! that drive, Choose folder and Use default.
//!
//! Every call goes through the [`DelayFolderSettings`] port on the
//! background executor, one at a time; the folder dialog is the shared
//! one of `native::file_dialog`. The next delay uses the folder; a delay
//! already running keeps its file.

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Role, Stateful};
use openrecord_application::ports::delay_folder::{
    DelayFolderError, DelayFolderSettings, DelayFolderSource, DelayFolderState,
};
use openrecord_application::ports::volume_space::VolumeSpace;

use super::super::page::{error_note, note};
use super::super::recording::{path_box, problem_key};
use super::super::SettingsView;
use crate::components::{button, ButtonKind};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// What a button of the section does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FolderAction {
    /// Pick a folder in the system's dialog and keep it.
    Choose,
    /// Go back to the default folder.
    Reset,
}

impl FolderAction {
    fn id(self) -> &'static str {
        match self {
            Self::Choose => "delay-folder-choose",
            Self::Reset => "delay-folder-default",
        }
    }

    fn label(self) -> Key {
        match self {
            Self::Choose => Key::DelayFolderChoose,
            Self::Reset => Key::DelayFolderUseDefault,
        }
    }

    fn index(self) -> u64 {
        match self {
            Self::Choose => 0,
            Self::Reset => 1,
        }
    }
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct FolderRow {
    /// The folder as last read or changed; an error when the read
    /// failed. `None` until the first answer.
    shown: Option<Result<DelayFolderState, DelayFolderError>>,
    /// A read, a dialog or a change is in flight.
    busy: bool,
    /// Why the last change failed.
    problem: Option<(FolderAction, DelayFolderError)>,
}

impl FolderRow {
    /// Whether nothing was read and nothing asked yet.
    pub(super) fn needs_read(&self) -> bool {
        self.shown.is_none() && !self.busy
    }

    /// Start a read or a change; `false` while another is in flight.
    pub(super) fn begin(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        true
    }

    /// The dialog was cancelled or did not open: nothing changed.
    pub(super) fn cancelled(&mut self) {
        self.busy = false;
    }

    /// The port answered `result` to a read (`action` `None`) or to
    /// `action`. A failed change keeps the folder shown.
    pub(super) fn finish(
        &mut self,
        action: Option<FolderAction>,
        result: Result<DelayFolderState, DelayFolderError>,
    ) {
        self.busy = false;
        match (action, result) {
            (_, Ok(state)) => {
                self.shown = Some(Ok(state));
                self.problem = None;
            }
            (None, Err(error)) => self.shown = Some(Err(error)),
            (Some(action), Err(error)) => self.problem = Some((action, error)),
        }
    }

    /// Whether `action` can be pressed now.
    pub(super) fn is_enabled(&self, action: FolderAction) -> bool {
        if self.busy {
            return false;
        }
        match (&self.shown, action) {
            // An unreadable setting is saved again by either button.
            (Some(Err(DelayFolderError::NotSaved(_))), _) | (Some(Ok(_)), FolderAction::Choose) => {
                true
            }
            (Some(Ok(state)), FolderAction::Reset) => state.source == DelayFolderSource::Chosen,
            _ => false,
        }
    }
}

/// Where the folder comes from, in one sentence.
pub(super) fn origin_text(state: &DelayFolderState, language: Language) -> &'static str {
    match (state.source, &state.folder) {
        (DelayFolderSource::Chosen, _) => text(Key::FolderOriginChosen, language),
        (DelayFolderSource::Default, Some(_)) => text(Key::DelayFolderOriginDefault, language),
        (DelayFolderSource::Default, None) => text(Key::DelayFolderNone, language),
    }
}

/// The free-space line: whole gigabytes (2^30 bytes, as Windows counts
/// them) free and in all.
pub(super) fn space_text(space: Option<VolumeSpace>, language: Language) -> String {
    const GIB: u64 = 1 << 30;
    match space {
        Some(space) => {
            let free = (space.available / GIB).to_string();
            let total = (space.total / GIB).to_string();
            fill(
                Key::DelayFolderFree,
                language,
                &[("free", free.as_str()), ("total", total.as_str())],
            )
        }
        None => text(Key::DelayFolderFreeUnknown, language).to_owned(),
    }
}

/// `error` in one sentence of `language`, after `action` when one failed.
pub(super) fn error_text(
    action: Option<FolderAction>,
    error: &DelayFolderError,
    language: Language,
) -> String {
    match error {
        DelayFolderError::Problem(problem) => fill(
            Key::FolderRefused,
            language,
            &[("problem", text(problem_key(*problem), language))],
        ),
        // The adapter's own reason.
        DelayFolderError::NotSaved(reason) => match action {
            Some(FolderAction::Reset) => fill(
                Key::FolderNotSavedDefault,
                language,
                &[("reason", reason.as_str())],
            ),
            Some(FolderAction::Choose) => fill(
                Key::FolderNotSavedChosen,
                language,
                &[("reason", reason.as_str())],
            ),
            None => Reason::from(reason.clone()).said_in(language),
        },
        DelayFolderError::Unavailable => text(Key::DelayFolderUnavailable, language).to_owned(),
    }
}

/// The port, if the services are wired.
fn folders(cx: &App) -> Option<Arc<dyn DelayFolderSettings>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.delay_folder))
}

impl SettingsView {
    /// The ring file's folder: where it is, where that comes from, the
    /// free space, the buttons and the last problem.
    pub(super) fn delay_folder_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.delay.folder.needs_read() {
            self.read_delay_folder(cx);
        }
        let language = locale::language(cx);
        let panel = settings_panel(palette)
            .child(section_title(
                text(Key::DelayFolderSection, language),
                None,
                palette,
            ))
            .child(note(text(Key::DelayFolderHelp, language), palette));
        let panel = match &self.delay.folder.shown {
            None => return panel.child(note(text(Key::DelayFolderReading, language), palette)),
            Some(Err(DelayFolderError::Unavailable)) => {
                return panel.child(note(text(Key::DelayFolderUnavailable, language), palette));
            }
            Some(Err(error)) => panel.child(error_note(
                "delay-folder-unreadable",
                error_text(None, error, language),
                palette,
            )),
            Some(Ok(state)) => {
                let path = state
                    .folder
                    .as_ref()
                    .map(|folder| folder.display().to_string());
                panel
                    .children(path.map(|path| path_box(path.into(), palette)))
                    .child(note(origin_text(state, language), palette))
                    .child(note(space_text(state.space, language), palette))
            }
        };
        let buttons = div()
            .flex()
            .gap(px(spacing::S))
            .child(self.delay_folder_button(FolderAction::Choose, language, palette, cx))
            .child(self.delay_folder_button(FolderAction::Reset, language, palette, cx));
        let problem = self.delay.folder.problem.as_ref().map(|(action, error)| {
            error_note(
                "delay-folder-problem",
                error_text(Some(*action), error, language),
                palette,
            )
        });
        panel.child(buttons).children(problem)
    }

    fn delay_folder_button(
        &mut self,
        action: FolderAction,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let enabled = self.delay.folder.is_enabled(action);
        let kind = match action {
            FolderAction::Choose => ButtonKind::Primary,
            FolderAction::Reset => ButtonKind::Secondary,
        };
        let label = text(action.label(), language);
        let element = button(action.id(), label, kind, !enabled, palette)
            .role(Role::Button)
            .aria_label(label);
        if !enabled {
            return element;
        }
        let focus = self.focus.get("delay-folder", action.index(), cx);
        self.focusable(element, &focus, radius::MD, palette)
            .on_click(cx.listener(move |view, _, _, cx| match action {
                FolderAction::Choose => view.choose_delay_folder(cx),
                FolderAction::Reset => view.reset_delay_folder(cx),
            }))
    }

    /// Read the folder and its free space on the background executor.
    fn read_delay_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        if !self.delay.folder.begin() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { folders.state() })
                .await;
            this.update(cx, |view, cx| {
                view.delay.folder.finish(None, result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Pick a folder in the system's dialog, then keep it.
    fn choose_delay_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        if !self.delay.folder.begin() {
            return;
        }
        cx.notify();
        let picked = pick_path(
            OpenRequest::folder(text(Key::FolderPrompt, locale::language(cx))),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Picked::Chosen(folder) = picked.await else {
                // Cancelled, or the dialog did not open: nothing changed.
                this.update(cx, |view, cx| {
                    view.delay.folder.cancelled();
                    cx.notify();
                })
                .ok();
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { folders.choose(&folder) })
                .await;
            this.update(cx, |view, cx| {
                view.delay.folder.finish(Some(FolderAction::Choose), result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Go back to the default folder.
    fn reset_delay_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        if !self.delay.folder.begin() {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { folders.reset() })
                .await;
            this.update(cx, |view, cx| {
                view.delay.folder.finish(Some(FolderAction::Reset), result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};
    use openrecord_application::ports::recordings_folder::FolderProblem;

    use super::*;
    use crate::locale::Locale;
    use crate::theme::{Appearance, ThemeSettings};
    use crate::views::settings::SettingsCategory;

    const EN: Language = Language::English;
    const FR: Language = Language::French;
    const GIB: u64 = 1 << 30;

    fn folder() -> PathBuf {
        std::env::temp_dir().join("Delay")
    }

    fn state(source: DelayFolderSource) -> DelayFolderState {
        DelayFolderState {
            folder: Some(folder()),
            source,
            space: Some(VolumeSpace {
                available: 312 * GIB + 5,
                total: 1863 * GIB,
            }),
        }
    }

    #[test]
    fn nothing_can_be_pressed_before_the_folder_is_read_or_while_busy() {
        let mut row = FolderRow::default();
        assert!(row.needs_read());
        assert!(!row.is_enabled(FolderAction::Choose));
        assert!(row.begin());
        assert!(!row.begin(), "one call at a time");
        assert!(!row.needs_read());
        row.finish(None, Ok(state(DelayFolderSource::Default)));
        assert!(row.is_enabled(FolderAction::Choose));
        assert!(!row.is_enabled(FolderAction::Reset), "already the default");
        row.finish(
            Some(FolderAction::Choose),
            Ok(state(DelayFolderSource::Chosen)),
        );
        assert!(row.is_enabled(FolderAction::Reset));
        assert!(row.begin());
        assert!(!row.is_enabled(FolderAction::Choose));
        row.cancelled();
        assert!(row.is_enabled(FolderAction::Choose));
    }

    #[test]
    fn a_refused_folder_is_said_and_the_shown_folder_stays() {
        let mut row = FolderRow::default();
        row.finish(None, Ok(state(DelayFolderSource::Default)));
        let refused = DelayFolderError::Problem(FolderProblem::ReadOnly);
        row.finish(Some(FolderAction::Choose), Err(refused.clone()));
        assert_eq!(row.problem, Some((FolderAction::Choose, refused.clone())));
        assert_eq!(row.shown, Some(Ok(state(DelayFolderSource::Default))));
        assert_eq!(
            error_text(Some(FolderAction::Choose), &refused, EN),
            "Could not use that folder. The folder is read-only."
        );
        row.finish(
            Some(FolderAction::Choose),
            Ok(state(DelayFolderSource::Chosen)),
        );
        assert_eq!(row.problem, None);
    }

    #[test]
    fn an_unreadable_setting_can_be_saved_again_and_an_unavailable_one_cannot() {
        let mut row = FolderRow::default();
        row.finish(None, Err(DelayFolderError::NotSaved("broken".into())));
        assert!(row.is_enabled(FolderAction::Choose) && row.is_enabled(FolderAction::Reset));
        let mut row = FolderRow::default();
        row.finish(None, Err(DelayFolderError::Unavailable));
        assert!(!row.is_enabled(FolderAction::Choose) && !row.is_enabled(FolderAction::Reset));
        assert_eq!(
            error_text(None, &DelayFolderError::Unavailable, EN),
            DelayFolderError::Unavailable.to_string()
        );
        let unsaved = DelayFolderError::NotSaved("disk full".into());
        assert_eq!(
            error_text(Some(FolderAction::Reset), &unsaved, EN),
            "Could not save the default folder: disk full."
        );
        let unread = DelayFolderError::NotSaved("The disk is full.".into());
        assert_eq!(
            error_text(None, &unread, Language::French),
            "Le disque est plein."
        );
    }

    #[test]
    fn the_section_says_where_the_folder_comes_from_and_the_free_space() {
        assert_eq!(
            origin_text(&state(DelayFolderSource::Default), EN),
            "The default: Open Record's cache folder."
        );
        assert_eq!(
            origin_text(&state(DelayFolderSource::Chosen), EN),
            "Chosen by you."
        );
        let nothing = DelayFolderState {
            folder: None,
            source: DelayFolderSource::Default,
            space: None,
        };
        assert_eq!(
            origin_text(&nothing, EN),
            "This system names no cache folder. Choose one."
        );
        let space = state(DelayFolderSource::Default).space;
        assert_eq!(
            space_text(space, EN),
            "312 GB free of 1863 GB on this drive."
        );
        assert_eq!(
            space_text(space, FR),
            "312\u{a0}Go libres sur 1863\u{a0}Go sur ce disque."
        );
        assert_eq!(
            space_text(None, EN),
            "Free space on this drive could not be read."
        );
    }

    /// A port answering from memory and counting its calls.
    #[derive(Default)]
    struct Fake {
        chosen: Mutex<Option<PathBuf>>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Fake {
        fn now(&self) -> DelayFolderState {
            match self.chosen.lock().unwrap().clone() {
                Some(_) => state(DelayFolderSource::Chosen),
                None => state(DelayFolderSource::Default),
            }
        }
    }

    impl DelayFolderSettings for Fake {
        fn state(&self) -> Result<DelayFolderState, DelayFolderError> {
            self.calls.lock().unwrap().push("state");
            Ok(self.now())
        }

        fn choose(&self, folder: &Path) -> Result<DelayFolderState, DelayFolderError> {
            self.calls.lock().unwrap().push("choose");
            *self.chosen.lock().unwrap() = Some(folder.to_path_buf());
            Ok(self.now())
        }

        fn reset(&self) -> Result<DelayFolderState, DelayFolderError> {
            self.calls.lock().unwrap().push("reset");
            *self.chosen.lock().unwrap() = None;
            Ok(self.now())
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }

    #[test]
    fn the_page_reads_the_folder_and_goes_back_to_the_default() {
        let fake = Arc::new(Fake::default());
        *fake.chosen.lock().unwrap() = Some(folder());
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            delay_folder: Arc::clone(&fake) as Arc<dyn DelayFolderSettings>,
            ..UiServices::in_memory()
        });
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        app.set_global(Locale::from_system_tags(["en-US"]));
        let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
            SettingsView::new(WeakEntity::new_invalid(), cx)
        });
        let view = window.root(&mut app).expect("the window's root");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        view.update(&mut cx, |view, cx| {
            view.select(SettingsCategory::InstantDelay, cx);
        });
        frame(&mut cx);
        frame(&mut cx);
        view.read_with(&cx, |view, _| {
            assert_eq!(
                view.delay.folder.shown,
                Some(Ok(state(DelayFolderSource::Chosen)))
            );
            assert!(view.delay.folder.is_enabled(FolderAction::Reset));
        });
        view.update(&mut cx, SettingsView::reset_delay_folder);
        frame(&mut cx);
        view.read_with(&cx, |view, _| {
            assert_eq!(
                view.delay.folder.shown,
                Some(Ok(state(DelayFolderSource::Default)))
            );
        });
        // One read when the page opened, then the reset: no read per frame.
        assert_eq!(*fake.calls.lock().unwrap(), ["state", "reset"]);
    }
}
