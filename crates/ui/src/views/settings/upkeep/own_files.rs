//! The crash logs and how long Open Record keeps its own files, on the
//! Privacy page (ADR-0344).
//!
//! The crash logs are shown with their folder, a button that opens it and
//! one that deletes them, after a question. Files are removed by age only
//! once the user turned it on: the button first reads what would go now,
//! then asks, naming each kind of file and that no recording is ever one
//! of them.

use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Role};
use openrecord_application::ports::own_files::{
    CrashLogsKept, FileTally, OwnFileKind, OwnFiles, OwnFilesError, OwnFilesSettings, OwnFilesState,
};
use openrecord_application::ports::preferences::{DEFAULT_KEEP_DAYS, MAX_KEEP_DAYS, MIN_KEEP_DAYS};

use super::super::page::{error_note, note};
use super::super::plugins::size_text;
use super::super::recording::path_box;
use super::super::SettingsView;
use super::NumberField;
use crate::components::{glass_panel, section_header, ButtonKind, TextInputEvent};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// The question open on the page, one at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Question {
    /// Delete every crash log?
    DeleteCrashLogs,
    /// Remove files older than `days`? `files` would go now.
    Keep {
        /// The days asked about.
        days: u32,
        /// What would go now, by kind.
        files: Vec<OwnFiles>,
    },
}

/// What the last change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Did {
    /// This many crash logs were deleted.
    DeletedCrashLogs(u32),
    /// The days were saved and this many files removed.
    Kept(u32),
    /// Removing by age was turned off.
    Stopped,
}

/// The state of both sections.
#[derive(Debug, Default)]
pub(super) struct OwnFilesSection {
    /// The files as last read; `None` until the first answer.
    pub(super) shown: Option<Result<OwnFilesState, OwnFilesError>>,
    /// A read or a change is in flight.
    pub(super) busy: bool,
    /// The question asked.
    pub(super) question: Option<Question>,
    /// How the last change ended.
    pub(super) ended: Option<Result<Did, OwnFilesError>>,
    /// The days field, made when the section is first drawn after a read.
    pub(super) days: Option<NumberField>,
}

impl OwnFilesSection {
    /// Read again next time and close the question, unless a call is in
    /// flight.
    pub(super) fn forget(&mut self) {
        if !self.busy {
            *self = Self::default();
        }
    }
}

/// `error` in one sentence of `language`.
pub(super) fn error_text(error: &OwnFilesError, language: Language) -> String {
    match error {
        OwnFilesError::NotRead(kind) => fill(
            Key::OwnFilesNotRead,
            language,
            &[("reason", &Reason::from(kind.to_string()).said_in(language))],
        ),
        OwnFilesError::NotDeleted(count) => fill(
            Key::OwnFilesNotDeleted,
            language,
            &[("count", &count.to_string())],
        ),
        OwnFilesError::NotSaved(reason) => {
            fill(Key::OwnFilesNotSaved, language, &[("reason", reason)])
        }
        // The sections are not shown then.
        OwnFilesError::Unavailable => error.to_string(),
    }
}

/// `key` with the count and the size of `tally`.
fn tally_text(key: Key, tally: FileTally, language: Language) -> String {
    fill(
        key,
        language,
        &[
            ("count", &tally.files.to_string()),
            ("size", &size_text(tally.bytes, language)),
        ],
    )
}

/// What the question about `days` says: what goes now, by kind, and what
/// never does.
pub(super) fn keep_question(days: u32, files: &[OwnFiles], language: Language) -> Vec<String> {
    let mut lines = vec![fill(
        Key::KeepQuestion,
        language,
        &[("days", &days.to_string())],
    )];
    lines.extend(files.iter().map(|of| {
        let key = match of.kind {
            OwnFileKind::CrashLogs => Key::KeepCrashNow,
            OwnFileKind::UpdateInstallers => Key::KeepInstallersNow,
        };
        tally_text(key, of.tally, language)
    }));
    lines.push(text(Key::KeepNever, language).to_owned());
    lines
}

fn did_text(did: Did, language: Language) -> String {
    let count = |key, count: u32| fill(key, language, &[("count", &count.to_string())]);
    match did {
        Did::DeletedCrashLogs(files) => count(Key::CrashDeleted, files),
        Did::Kept(files) => count(Key::KeepSaved, files),
        Did::Stopped => text(Key::KeepStopped, language).to_owned(),
    }
}

/// The port, if the services are wired.
fn own_files(cx: &App) -> Option<Arc<dyn OwnFilesSettings>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.upkeep.own_files))
}

impl SettingsView {
    /// The crash logs, then how long files are kept; nothing where this
    /// build keeps no such file.
    pub(in super::super) fn own_files_sections(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        if self.upkeep.own_files.shown.is_none() {
            self.read_own_files(cx);
        }
        if self.upkeep.own_files.shown == Some(Err(OwnFilesError::Unavailable)) {
            return Vec::new();
        }
        vec![
            self.crash_section(palette, cx),
            self.keep_section(palette, cx),
        ]
    }

    /// The crash logs kept: where, how many, Open folder and Delete.
    fn crash_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::CrashSection, language),
            None,
            palette,
        ));
        let kept = match &self.upkeep.own_files.shown {
            None => return panel.child(note(text(Key::CopiesReading, language), palette)),
            Some(Err(error)) => {
                return panel.child(error_note(
                    "own-files-unreadable",
                    error_text(error, language),
                    palette,
                ))
            }
            Some(Ok(state)) => state.crash_logs.clone(),
        };
        let Some(CrashLogsKept { folder, tally }) = kept else {
            return panel.child(note(text(Key::PrivacyNoLogFile, language), palette));
        };
        let panel = panel
            .child(note(text(Key::CrashHelp, language), palette))
            .child(path_box(folder.display().to_string().into(), palette))
            .child(note(
                if tally.is_empty() {
                    text(Key::CrashNone, language).to_owned()
                } else {
                    tally_text(Key::CrashCount, tally, language)
                },
                palette,
            ));
        if self.upkeep.own_files.question == Some(Question::DeleteCrashLogs) {
            return panel
                .child(
                    div()
                        .id("crash-question")
                        .role(Role::Alert)
                        .child(text(Key::CrashQuestion, language)),
                )
                .child(self.answers(
                    ("crash-delete-confirm", Key::CrashConfirm),
                    palette,
                    cx,
                    Self::delete_crash_logs,
                ));
        }
        // The folder is only made by the first crash.
        let some = !tally.is_empty();
        let can_delete = some && !self.upkeep.own_files.busy;
        let open = self
            .upkeep_button(
                "crash-open",
                Key::CrashOpen,
                ButtonKind::Secondary,
                some,
                palette,
                cx,
            )
            .when(some, |open| {
                open.on_click(cx.listener(move |_, _, _, cx| {
                    let opener = Arc::clone(&cx.global::<UiServices>().media.opener);
                    opener.open_folder(&folder, cx);
                }))
            });
        let delete = self
            .upkeep_button(
                "crash-delete",
                Key::CrashDelete,
                ButtonKind::Secondary,
                can_delete,
                palette,
                cx,
            )
            .when(can_delete, |delete| {
                delete.on_click(cx.listener(|view, _, _, cx| {
                    view.upkeep.own_files.ended = None;
                    view.upkeep.own_files.question = Some(Question::DeleteCrashLogs);
                    cx.notify();
                }))
            });
        panel
            .child(row().child(open).child(delete))
            .children(self.ended_line(true, palette, cx))
    }

    /// How long files are kept: what is removed, the days, and the
    /// question before it is turned on.
    fn keep_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette)
            .child(section_header(
                text(Key::KeepSection, language),
                None,
                palette,
            ))
            .child(note(text(Key::KeepWhat, language), palette))
            .child(note(text(Key::KeepOthers, language), palette));
        // What could not be read is said above.
        let Some(Ok(state)) = &self.upkeep.own_files.shown else {
            return panel;
        };
        let kept = state.keep_days;
        let panel = panel.child(match kept {
            Some(days) => fill(Key::KeepOn, language, &[("days", &days.to_string())]),
            None => text(Key::KeepOff, language).to_owned(),
        });
        if let Some(Question::Keep { days, files }) = self.upkeep.own_files.question.clone() {
            let mut question = div()
                .id("keep-question")
                .role(Role::Alert)
                .flex()
                .flex_col()
                .gap(px(spacing::XS));
            for line in keep_question(days, &files, language) {
                question = question.child(div().child(line));
            }
            return panel.child(question).child(self.answers(
                ("keep-confirm", Key::KeepConfirm),
                palette,
                cx,
                move |view, cx| view.keep_files(Some(days), cx),
            ));
        }
        let mut field = self.upkeep.own_files.days.take().unwrap_or_else(|| {
            NumberField::new(
                kept.unwrap_or(DEFAULT_KEEP_DAYS),
                Key::KeepLabel,
                MIN_KEEP_DAYS..=MAX_KEEP_DAYS,
                edited,
                cx,
            )
        });
        let typed = field.number(cx).ok();
        let drawn = field.draw(Key::KeepHelp, palette, cx);
        self.upkeep.own_files.days = Some(field);
        let idle = !self.upkeep.own_files.busy;
        let can_ask = idle && typed.is_some() && typed != kept;
        let can_stop = idle && kept.is_some();
        let ask = self
            .upkeep_button(
                "keep-ask",
                if kept.is_some() {
                    Key::KeepChange
                } else {
                    Key::KeepTurnOn
                },
                ButtonKind::Secondary,
                can_ask,
                palette,
                cx,
            )
            .when(can_ask, |ask| {
                ask.on_click(cx.listener(|view, _, _, cx| view.ask_to_keep(cx)))
            });
        let stop = kept.map(|_| {
            self.upkeep_button(
                "keep-stop",
                Key::KeepTurnOff,
                ButtonKind::Secondary,
                can_stop,
                palette,
                cx,
            )
            .when(can_stop, |stop| {
                stop.on_click(cx.listener(|view, _, _, cx| view.keep_files(None, cx)))
            })
        });
        panel
            .child(drawn)
            .child(row().justify_end().children(stop).child(ask))
            .children(self.ended_line(false, palette, cx))
    }

    /// Cancel, then the button that does what the question says.
    fn answers(
        &mut self,
        (id, label): (&'static str, Key),
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        confirm: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> Div {
        let cancel = self
            .upkeep_button(
                "own-files-cancel",
                Key::OwnFilesCancel,
                ButtonKind::Quiet,
                true,
                palette,
                cx,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.upkeep.own_files.question = None;
                cx.notify();
            }));
        let confirm = self
            .upkeep_button(id, label, ButtonKind::Danger, true, palette, cx)
            .on_click(cx.listener(move |view, _, _, cx| confirm(view, cx)));
        row().justify_end().child(cancel).child(confirm)
    }

    /// How the last change ended, in the section it was made in.
    fn ended_line(
        &self,
        crash: bool,
        palette: &Palette,
        cx: &Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let language = locale::language(cx);
        match self.upkeep.own_files.ended.as_ref()? {
            Ok(did) => (matches!(did, Did::DeletedCrashLogs(_)) == crash)
                .then(|| note(did_text(*did, language), palette).into_any_element()),
            Err(error) => (matches!(error, OwnFilesError::NotDeleted(_)) == crash).then(|| {
                error_note("own-files-problem", error_text(error, language), palette)
                    .into_any_element()
            }),
        }
    }

    /// Read what would go with the days typed, then ask.
    fn ask_to_keep(&mut self, cx: &mut Context<'_, Self>) {
        let typed = self.upkeep.own_files.days.as_ref();
        let Some(days) = typed.and_then(|days| days.number(cx).ok()) else {
            return;
        };
        self.with_own_files(
            cx,
            move |files| files.would_remove(days),
            move |section, answer| match answer {
                Ok(files) => section.question = Some(Question::Keep { days, files }),
                Err(error) => section.ended = Some(Err(error)),
            },
        );
    }

    /// Keep files `days` days, or stop removing them by age.
    fn keep_files(&mut self, days: Option<u32>, cx: &mut Context<'_, Self>) {
        self.change_own_files(cx, move |files| {
            files.keep(days).map(|removed| match days {
                Some(_) => Did::Kept(removed.iter().map(|of| of.tally.files).sum()),
                None => Did::Stopped,
            })
        });
    }

    fn delete_crash_logs(&mut self, cx: &mut Context<'_, Self>) {
        self.change_own_files(cx, |files| {
            files
                .delete_crash_logs()
                .map(|deleted| Did::DeletedCrashLogs(deleted.files))
        });
    }

    fn read_own_files(&mut self, cx: &mut Context<'_, Self>) {
        self.with_own_files(
            cx,
            |files| files.state(),
            |section, state| {
                section.shown = Some(state);
            },
        );
    }

    /// Make a change, then read the files again.
    fn change_own_files(
        &mut self,
        cx: &mut Context<'_, Self>,
        change: impl FnOnce(&dyn OwnFilesSettings) -> Result<Did, OwnFilesError> + Send + 'static,
    ) {
        self.with_own_files(
            cx,
            move |files| (change(files), files.state()),
            |section, (ended, state)| {
                // The days typed are the ones kept, or shown again as they
                // are after Turn off.
                section.question = None;
                section.ended = Some(ended);
                section.shown = Some(state);
            },
        );
    }

    /// Make `call` on the background executor, then `then` with its
    /// answer; nothing while another call is in flight.
    fn with_own_files<T: Send + 'static>(
        &mut self,
        cx: &mut Context<'_, Self>,
        call: impl FnOnce(&dyn OwnFilesSettings) -> T + Send + 'static,
        then: impl FnOnce(&mut OwnFilesSection, T) + 'static,
    ) {
        let Some(files) = own_files(cx).filter(|_| !self.upkeep.own_files.busy) else {
            return;
        };
        self.upkeep.own_files.busy = true;
        self.upkeep.own_files.ended = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { call(files.as_ref()) })
                .await;
            this.update(cx, |view, cx| {
                view.upkeep.own_files.busy = false;
                then(&mut view.upkeep.own_files, answer);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn row() -> Div {
    div().flex().flex_wrap().gap(px(spacing::S))
}

fn edited(view: &mut SettingsView, event: &TextInputEvent, cx: &mut Context<'_, SettingsView>) {
    match event {
        TextInputEvent::Submitted => view.ask_to_keep(cx),
        TextInputEvent::Changed => view.upkeep.own_files.ended = None,
        TextInputEvent::Cancelled => {}
    }
}
