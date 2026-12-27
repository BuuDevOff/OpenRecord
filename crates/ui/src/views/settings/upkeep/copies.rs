//! The folder for repaired copies on the Recovery page (ADR-0344): the
//! folder chosen with its free space, or that copies go next to their
//! recording, Choose folder and the way back.
//!
//! The port checks a folder before it keeps it. The next repair reads the
//! choice; copies made before stay where they are.

use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div};
use openrecord_application::ports::copies_folder::{
    CopiesFolderError, CopiesFolderSettings, CopiesFolderState,
};
use openrecord_application::ports::volume_space::VolumeSpace;

use super::super::page::{error_note, note, section_title, settings_panel};
use super::super::recording::{path_box, problem_key};
use super::super::SettingsView;
use crate::components::ButtonKind;
use crate::locale::{self, fill, text, Key, Language};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct CopiesRow {
    /// The folder as last read or changed; an error when the read failed.
    /// `None` until the first answer.
    pub(super) shown: Option<Result<CopiesFolderState, CopiesFolderError>>,
    /// A read, a dialog or a change is in flight.
    pub(super) busy: bool,
    /// Why the last change failed.
    pub(super) problem: Option<CopiesFolderError>,
}

impl CopiesRow {
    /// Read again next time, unless a call is in flight.
    pub(super) fn forget(&mut self) {
        if !self.busy {
            *self = Self::default();
        }
    }

    /// Whether the folder can be changed now: also when the choice could
    /// not be read, so that it can be saved again.
    pub(super) fn can_choose(&self) -> bool {
        !self.busy
            && matches!(
                self.shown,
                Some(Ok(_) | Err(CopiesFolderError::NotSaved(_)))
            )
    }

    /// Whether there is a folder to give up.
    pub(super) fn can_reset(&self) -> bool {
        self.can_choose() && !matches!(&self.shown, Some(Ok(state)) if state.folder.is_none())
    }

    /// The port answered a read (`changed` false) or a change. A failed
    /// change keeps the folder shown.
    pub(super) fn finish(
        &mut self,
        changed: bool,
        result: Result<CopiesFolderState, CopiesFolderError>,
    ) {
        self.busy = false;
        match result {
            Err(error) if changed => self.problem = Some(error),
            result => {
                self.shown = Some(result);
                self.problem = None;
            }
        }
    }
}

/// `error` in one sentence of `language`; `changed` when a change failed
/// rather than the read.
pub(super) fn error_text(changed: bool, error: &CopiesFolderError, language: Language) -> String {
    match error {
        CopiesFolderError::Problem(problem) => fill(
            Key::FolderRefused,
            language,
            &[("problem", text(problem_key(*problem), language))],
        ),
        CopiesFolderError::NotSaved(reason) => fill(
            if changed {
                Key::CopiesNotSaved
            } else {
                Key::CopiesNotRead
            },
            language,
            &[("reason", reason)],
        ),
        // The section is not shown then.
        CopiesFolderError::Unavailable => text(Key::CopiesUnavailable, language).to_owned(),
    }
}

/// The free space of a folder chosen, or that it cannot be reached.
pub(super) fn space_text(space: Option<VolumeSpace>, language: Language) -> String {
    const GIB: u64 = 1 << 30;
    match space {
        Some(space) => fill(
            Key::DelayFolderFree,
            language,
            &[
                ("free", &(space.available / GIB).to_string()),
                ("total", &(space.total / GIB).to_string()),
            ],
        ),
        None => text(Key::CopiesGone, language).to_owned(),
    }
}

/// The port, if the services are wired.
fn folders(cx: &App) -> Option<Arc<dyn CopiesFolderSettings>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.upkeep.copies))
}

impl SettingsView {
    /// The section; `None` where no folder can be chosen.
    pub(in super::super) fn copies_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        if self.upkeep.copies.shown.is_none() {
            self.ask_copies(false, cx, |folders| folders.state());
        }
        let language = locale::language(cx);
        let panel = settings_panel(palette)
            .child(section_title(
                text(Key::CopiesSection, language),
                None,
                palette,
            ))
            .child(note(text(Key::CopiesHelp, language), palette));
        let panel = match &self.upkeep.copies.shown {
            Some(Err(CopiesFolderError::Unavailable)) => return None,
            None => panel.child(note(text(Key::CopiesReading, language), palette)),
            Some(Err(error)) => panel.child(error_note(
                "copies-unreadable",
                error_text(false, error, language),
                palette,
            )),
            Some(Ok(state)) => match &state.folder {
                Some(folder) => panel
                    .child(path_box(folder.display().to_string().into(), palette))
                    .child(note(space_text(state.space, language), palette)),
                None => panel.child(note(text(Key::CopiesBeside, language), palette)),
            },
        };
        let (can_choose, can_reset) = (
            self.upkeep.copies.can_choose(),
            self.upkeep.copies.can_reset(),
        );
        let choose = self
            .upkeep_button(
                "copies-choose",
                Key::CopiesChoose,
                ButtonKind::Secondary,
                can_choose,
                palette,
                cx,
            )
            .when(can_choose, |choose| {
                choose.on_click(cx.listener(|view, _, _, cx| view.choose_copies_folder(cx)))
            });
        let reset = self
            .upkeep_button(
                "copies-reset",
                Key::CopiesReset,
                ButtonKind::Secondary,
                can_reset,
                palette,
                cx,
            )
            .when(can_reset, |reset| {
                reset.on_click(cx.listener(|view, _, _, cx| {
                    view.ask_copies(true, cx, |folders| folders.reset());
                }))
            });
        let problem =
            self.upkeep.copies.problem.as_ref().map(|error| {
                error_note("copies-problem", error_text(true, error, language), palette)
            });
        Some(
            panel
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(spacing::S))
                        .child(choose)
                        .child(reset),
                )
                .children(problem),
        )
    }

    /// Make `call` on the background executor, unless one is in flight.
    pub(super) fn ask_copies(
        &mut self,
        changes: bool,
        cx: &mut Context<'_, Self>,
        call: impl FnOnce(&dyn CopiesFolderSettings) -> Result<CopiesFolderState, CopiesFolderError>
            + Send
            + 'static,
    ) {
        let Some(folders) = folders(cx).filter(|_| !self.upkeep.copies.busy) else {
            return;
        };
        self.upkeep.copies.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { call(folders.as_ref()) })
                .await;
            this.update(cx, |view, cx| {
                view.upkeep.copies.finish(changes, result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Pick a folder in the system's dialog, then keep it.
    fn choose_copies_folder(&mut self, cx: &mut Context<'_, Self>) {
        if self.upkeep.copies.busy {
            return;
        }
        self.upkeep.copies.busy = true;
        cx.notify();
        let picked = pick_path(
            OpenRequest::folder(text(Key::FolderPrompt, locale::language(cx))),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |view, cx| {
                // Cancelled, or the dialog did not open: nothing changed.
                view.upkeep.copies.busy = false;
                if let Picked::Chosen(folder) = picked {
                    view.ask_copies(true, cx, move |folders| folders.choose(&folder));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
