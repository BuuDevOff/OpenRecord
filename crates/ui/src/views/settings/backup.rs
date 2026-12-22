//! The Settings backup section of the Advanced page (`TASK.md` 3.4,
//! ADR-0063, ADR-0159): export the settings to one archive file, import
//! one, or reset every setting to its default.
//!
//! Export asks where to write the archive and writes it at once. Import
//! asks for a file, checks it as a dry run, shows what it would replace
//! and asks before it schedules anything. Reset asks first too. Import and
//! reset apply the next time Open Record starts, before any setting is
//! read, and each file they replace is kept beside it as a copy; the
//! section says what is waiting and can cancel it. Every call runs on the
//! background executor. Paths are never logged or shown.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, KeyDownEvent, Role};
use openrecord_application::ports::settings_archive::{
    ExportReport, ImportPreview, PendingSettings, Scheduled, SettingsArchive, SettingsArchiveError,
    SettingsFile, NOT_INCLUDED,
};

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{button, glass_panel, section_header, ButtonKind};
use crate::native::file_dialog::{pick_new_path, pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// The section's title.
pub(super) const TITLE: &str = "Settings backup";

/// What the section says first.
pub(super) const INTRO: &str = "Export saves your settings in one file that you can import \
                                here or on another computer. Import and reset take effect the \
                                next time Open Record starts, and each file they replace is \
                                kept beside it as a copy.";

/// The question before an import is scheduled.
pub(super) const IMPORT_QUESTION: &str =
    "Import these settings? They take effect the next time Open Record starts.";

/// The question before a reset is scheduled.
pub(super) const RESET_QUESTION: &str = "Reset every setting to its default the next time \
                                         Open Record starts? Each settings file is kept beside \
                                         it as a copy, and the stream keys of your destinations \
                                         are deleted from the credential store.";

/// Name offered for an export.
const EXPORT_NAME: &str = "open-record-settings.json";

/// Focus names of the section's controls.
pub(super) const EXPORT_FOCUS: &str = "backup-export";
pub(super) const IMPORT_FOCUS: &str = "backup-import";
pub(super) const RESET_FOCUS: &str = "backup-reset";
pub(super) const CANCEL_PENDING_FOCUS: &str = "backup-cancel-pending";
pub(super) const KEEP_FOCUS: &str = "backup-keep";
pub(super) const CONFIRM_FOCUS: &str = "backup-confirm";

/// A button of the section: its focus name, its label and its kind.
#[derive(Debug, Clone, Copy)]
struct Spec(&'static str, &'static str, ButtonKind);

/// What the section is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    /// Writing an archive.
    Export,
    /// Checking or scheduling an import.
    Import,
    /// Scheduling a reset.
    Reset,
    /// Cancelling what waits for the next start.
    Cancel,
}

impl Action {
    /// The start of a message saying the action failed.
    fn failed(self) -> &'static str {
        match self {
            Self::Export => "Could not export the settings.",
            Self::Import => "Could not import the settings.",
            Self::Reset => "Could not reset the settings.",
            Self::Cancel => "Could not cancel the change waiting for the next start.",
        }
    }
}

/// What the section asks before it schedules a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Question {
    /// Import the archive at `from`, which the dry run described.
    Import {
        /// The archive the user picked.
        from: PathBuf,
        /// What importing it would do.
        preview: ImportPreview,
    },
    /// Reset every setting.
    Reset,
}

/// The outcome of the last action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Notice {
    /// An archive was written.
    Exported(ExportReport),
    /// A change was cancelled.
    Cancelled,
    /// An action failed.
    Failed(Action, SettingsArchiveError),
    /// The system file dialog did not open.
    NoDialog(Action),
}

/// The state of the section.
#[derive(Debug, Default)]
pub(super) struct BackupSection {
    /// The action under way.
    pub busy: Option<Action>,
    /// The question shown, if any.
    pub question: Option<Question>,
    /// The outcome of the last action.
    pub notice: Option<Notice>,
    /// The change waiting for the next start.
    pub waiting: Waiting,
}

/// What the section knows of the change waiting for the next start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Waiting {
    /// Not read yet.
    #[default]
    Unread,
    /// Being read.
    Reading,
    /// Nothing waits.
    Nothing,
    /// This change waits.
    Change(Scheduled),
}

impl From<Option<Scheduled>> for Waiting {
    fn from(scheduled: Option<Scheduled>) -> Self {
        scheduled.map_or(Self::Nothing, Self::Change)
    }
}

/// `files` as words inside a sentence: "preferences, scenes and
/// destinations".
pub(super) fn listed(files: &[SettingsFile]) -> String {
    let nouns: Vec<&str> = files.iter().map(|file| file.noun()).collect();
    match nouns.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What the section says under its intro: the secrets an archive never
/// holds.
pub(super) fn secrets_note() -> String {
    let [first, second, third] = NOT_INCLUDED;
    format!(
        "{first}, {} and {third} are never included: they stay in this computer's credential \
         store.",
        second.to_lowercase()
    )
}

/// What the section says once an archive is written.
pub(super) fn export_notice(report: &ExportReport) -> String {
    let mut text = format!("Settings exported: {}.", listed(&report.files));
    if report.destinations > 0 {
        text.push_str(" The destinations are in it without their stream keys.");
    }
    if !report.left_out.is_empty() {
        text.push_str(" Left out because this build cannot read them: ");
        text.push_str(&listed(&report.left_out));
        text.push('.');
    }
    text
}

/// What the dry run found, one line each, above the import question.
pub(super) fn preview_lines(preview: &ImportPreview) -> Vec<String> {
    let replaced: Vec<SettingsFile> = preview
        .files
        .iter()
        .filter(|file| file.replaces)
        .map(|file| file.file)
        .collect();
    let added: Vec<SettingsFile> = preview
        .files
        .iter()
        .filter(|file| !file.replaces)
        .map(|file| file.file)
        .collect();
    let mut lines = Vec::new();
    if !replaced.is_empty() {
        lines.push(format!(
            "Replaces your {}; the current files are kept as copies.",
            listed(&replaced)
        ));
    }
    if !added.is_empty() {
        lines.push(format!("Adds {}.", listed(&added)));
    }
    if !preview.kept.is_empty() {
        lines.push(format!(
            "Leaves your {} as they are.",
            listed(&preview.kept)
        ));
    }
    match preview.destinations {
        0 => {}
        1 => lines.push(
            "1 destination comes without its stream key: on the computer it was exported from \
             the key is found again unless the destination changed since; elsewhere, add it \
             again."
                .to_owned(),
        ),
        count => lines.push(format!(
            "{count} destinations come without their stream keys: on the computer they were \
             exported from the keys of those that did not change since are found again; \
             elsewhere, add each key again."
        )),
    }
    match preview.keys_deleted {
        0 => {}
        1 => lines.push(
            "1 of your destinations is different or missing in this file: its saved stream key \
             and sign-in are deleted from this computer."
                .to_owned(),
        ),
        count => lines.push(format!(
            "{count} of your destinations are different or missing in this file: their saved \
             stream keys and sign-ins are deleted from this computer."
        )),
    }
    lines
}

/// What the section says about the change waiting for the next start.
pub(super) fn scheduled_line(scheduled: &Scheduled) -> String {
    match scheduled {
        Scheduled::Import(files) => format!(
            "An import of your {} is waiting: it takes effect the next time Open Record starts.",
            listed(files)
        ),
        Scheduled::Reset(_) => "A reset is waiting: the settings go back to their defaults the \
                                next time Open Record starts."
            .to_owned(),
    }
}

/// What the section says about the last outcome.
pub(super) fn notice_text(notice: &Notice) -> String {
    match notice {
        Notice::Exported(report) => export_notice(report),
        Notice::Cancelled => "Cancelled: nothing changes at the next start.".to_owned(),
        Notice::Failed(action, error) => format!("{} {error}", action.failed()),
        Notice::NoDialog(action) => format!("{} The file dialog did not open.", action.failed()),
    }
}

/// The archive port, or `None` without services (headless previews).
fn archive_of(cx: &Context<'_, SettingsView>) -> Option<Arc<dyn SettingsArchive>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.settings_archive))
}

impl SettingsView {
    /// Read what waits for the next start, once per showing of the page.
    fn read_scheduled(&mut self, cx: &mut Context<'_, Self>) {
        if self.backup.waiting != Waiting::Unread {
            return;
        }
        let Some(archive) = archive_of(cx) else {
            self.backup.waiting = Waiting::Nothing;
            return;
        };
        self.backup.waiting = Waiting::Reading;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { archive.scheduled() })
                .await;
            this.update(cx, |view, cx| {
                match read {
                    Ok(scheduled) => view.backup.waiting = scheduled.into(),
                    Err(error) => {
                        view.backup.waiting = Waiting::Nothing;
                        view.backup.notice = Some(Notice::Failed(Action::Import, error));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Ask where to write the archive, and write it there.
    fn export_settings(&mut self, cx: &mut Context<'_, Self>) {
        let Some(archive) = archive_of(cx) else {
            return;
        };
        if self.backup.busy.is_some() {
            return;
        }
        self.backup.busy = Some(Action::Export);
        self.backup.question = None;
        self.backup.notice = None;
        cx.notify();
        // An empty folder lets the system dialog pick its own.
        let picked = pick_new_path(Path::new(""), Some(EXPORT_NAME), cx);
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => {
                    this.update(cx, |view, cx| view.finish(None, cx)).ok();
                    return;
                }
                Picked::Failed => {
                    this.update(cx, |view, cx| {
                        view.finish(Some(Notice::NoDialog(Action::Export)), cx);
                    })
                    .ok();
                    return;
                }
            };
            let written = cx
                .background_executor()
                .spawn(async move { archive.export(&path) })
                .await;
            this.update(cx, |view, cx| {
                let notice = match written {
                    Ok(report) => Notice::Exported(report),
                    Err(error) => Notice::Failed(Action::Export, error),
                };
                view.finish(Some(notice), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Ask for an archive, check it as a dry run, and ask about it.
    fn import_settings(&mut self, cx: &mut Context<'_, Self>) {
        let Some(archive) = archive_of(cx) else {
            return;
        };
        if self.backup.busy.is_some() {
            return;
        }
        self.backup.busy = Some(Action::Import);
        self.backup.question = None;
        self.backup.notice = None;
        cx.notify();
        let picked = pick_path(OpenRequest::file("Import"), cx);
        cx.spawn(async move |this, cx| {
            let from = match picked.await {
                Picked::Chosen(from) => from,
                Picked::Cancelled => {
                    this.update(cx, |view, cx| view.finish(None, cx)).ok();
                    return;
                }
                Picked::Failed => {
                    this.update(cx, |view, cx| {
                        view.finish(Some(Notice::NoDialog(Action::Import)), cx);
                    })
                    .ok();
                    return;
                }
            };
            let checked = {
                let from = from.clone();
                cx.background_executor()
                    .spawn(async move { archive.check_import(&from) })
                    .await
            };
            this.update(cx, |view, cx| match checked {
                Ok(preview) => {
                    view.backup.question = Some(Question::Import { from, preview });
                    view.pending_focus = Some(view.focus.get(KEEP_FOCUS, 0, cx));
                    view.finish(None, cx);
                }
                Err(error) => view.finish(Some(Notice::Failed(Action::Import, error)), cx),
            })
            .ok();
        })
        .detach();
    }

    /// Ask before a reset.
    fn ask_reset(&mut self, cx: &mut Context<'_, Self>) {
        if self.backup.busy.is_some() {
            return;
        }
        self.backup.question = Some(Question::Reset);
        self.backup.notice = None;
        self.pending_focus = Some(self.focus.get(KEEP_FOCUS, 0, cx));
        cx.notify();
    }

    /// Drop the question; nothing is scheduled.
    fn keep_settings(&mut self, cx: &mut Context<'_, Self>) {
        let back = match self.backup.question.take() {
            Some(Question::Reset) => RESET_FOCUS,
            _ => IMPORT_FOCUS,
        };
        self.pending_focus = Some(self.focus.get(back, 0, cx));
        cx.notify();
    }

    /// Schedule what the question asked about.
    fn confirm(&mut self, cx: &mut Context<'_, Self>) {
        let Some(archive) = archive_of(cx) else {
            return;
        };
        if self.backup.busy.is_some() {
            return;
        }
        let (action, request) = match self.backup.question.take() {
            Some(Question::Import { from, .. }) => {
                (Action::Import, PendingSettings::Import { from })
            }
            Some(Question::Reset) => (
                Action::Reset,
                PendingSettings::Reset(SettingsFile::ALL.to_vec()),
            ),
            None => return,
        };
        self.schedule(archive, action, request, cx);
    }

    /// Drop the change waiting for the next start.
    fn cancel_scheduled(&mut self, cx: &mut Context<'_, Self>) {
        let Some(archive) = archive_of(cx) else {
            return;
        };
        if self.backup.busy.is_some() {
            return;
        }
        self.backup.busy = Some(Action::Cancel);
        self.backup.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { archive.cancel().and_then(|()| archive.scheduled()) })
                .await;
            this.update(cx, |view, cx| match done {
                Ok(scheduled) => {
                    view.backup.waiting = scheduled.into();
                    view.pending_focus = Some(view.focus.get(IMPORT_FOCUS, 0, cx));
                    view.finish(Some(Notice::Cancelled), cx);
                }
                Err(error) => view.finish(Some(Notice::Failed(Action::Cancel, error)), cx),
            })
            .ok();
        })
        .detach();
    }

    fn schedule(
        &mut self,
        archive: Arc<dyn SettingsArchive>,
        action: Action,
        request: PendingSettings,
        cx: &mut Context<'_, Self>,
    ) {
        self.backup.busy = Some(action);
        self.backup.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    archive
                        .schedule(&request)
                        .and_then(|()| archive.scheduled())
                })
                .await;
            this.update(cx, |view, cx| match done {
                Ok(scheduled) => {
                    view.backup.waiting = scheduled.into();
                    view.pending_focus = Some(view.focus.get(CANCEL_PENDING_FOCUS, 0, cx));
                    view.finish(None, cx);
                }
                Err(error) => view.finish(Some(Notice::Failed(action, error)), cx),
            })
            .ok();
        })
        .detach();
    }

    /// The action under way ended with `notice`.
    fn finish(&mut self, notice: Option<Notice>, cx: &mut Context<'_, Self>) {
        self.backup.busy = None;
        self.backup.notice = notice;
        cx.notify();
    }

    /// The Settings backup panel of the Advanced page.
    pub(super) fn backup_panel(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        self.read_scheduled(cx);
        let mut panel = glass_panel(palette)
            .child(section_header(TITLE, None, palette))
            .child(div().child(INTRO))
            .child(note(secrets_note(), palette));
        let unavailable = cx.try_global::<UiServices>().map_or(Some(""), |services| {
            services.settings_archive.unavailable_reason()
        });
        if let Some(reason) = unavailable.filter(|reason| !reason.is_empty()) {
            panel = panel.child(note(reason, palette));
        }
        let enabled = unavailable.is_none() && self.backup.busy.is_none();
        if let Waiting::Change(scheduled) = self.backup.waiting.clone() {
            panel = panel.child(self.scheduled_row(&scheduled, enabled, palette, cx));
        }
        panel = match &self.backup.question {
            Some(question) => {
                let question = question.clone();
                panel.child(self.question_row(&question, palette, cx))
            }
            None => panel.child(self.backup_buttons(enabled, palette, cx)),
        };
        if let Some(notice) = &self.backup.notice {
            let text = notice_text(notice);
            panel = panel.child(match notice {
                Notice::Failed(..) | Notice::NoDialog(_) => {
                    error_note("backup-notice", text, palette).into_any_element()
                }
                Notice::Exported(_) | Notice::Cancelled => div()
                    .id("backup-notice")
                    .role(Role::Status)
                    .child(text)
                    .into_any_element(),
            });
        }
        panel.into_any_element()
    }

    /// A button of the section, focusable, clicking `on_click` when
    /// enabled.
    fn backup_button(
        &mut self,
        spec: Spec,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        on_click: fn(&mut Self, &mut Context<'_, Self>),
    ) -> AnyElement {
        let Spec(focus_name, label, kind) = spec;
        let focus = self.focus.get(focus_name, 0, cx);
        let control = self.focusable(
            button(focus_name, label, kind, !enabled, palette),
            &focus,
            radius::MD,
            palette,
        );
        if enabled {
            control
                .on_click(cx.listener(move |view, _, _, cx| on_click(view, cx)))
                .into_any_element()
        } else {
            control.into_any_element()
        }
    }

    fn backup_buttons(
        &mut self,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let busy = self.backup.busy;
        let export_label = if busy == Some(Action::Export) {
            "Exporting…"
        } else {
            "Export settings…"
        };
        let import_label = if busy == Some(Action::Import) {
            "Checking…"
        } else {
            "Import settings…"
        };
        let reset_label = if busy == Some(Action::Reset) {
            "Resetting…"
        } else {
            "Reset to defaults…"
        };
        let export = self.backup_button(
            Spec(EXPORT_FOCUS, export_label, ButtonKind::Secondary),
            enabled,
            palette,
            cx,
            Self::export_settings,
        );
        let import = self.backup_button(
            Spec(IMPORT_FOCUS, import_label, ButtonKind::Secondary),
            enabled,
            palette,
            cx,
            Self::import_settings,
        );
        let reset = self.backup_button(
            Spec(RESET_FOCUS, reset_label, ButtonKind::Secondary),
            enabled,
            palette,
            cx,
            Self::ask_reset,
        );
        div()
            .flex()
            .flex_wrap()
            .gap(px(spacing::M))
            .child(export)
            .child(import)
            .child(reset)
            .into_any_element()
    }

    fn scheduled_row(
        &mut self,
        scheduled: &Scheduled,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let label = match scheduled {
            Scheduled::Import(_) => "Cancel the import",
            Scheduled::Reset(_) => "Cancel the reset",
        };
        let cancel = self.backup_button(
            Spec(CANCEL_PENDING_FOCUS, label, ButtonKind::Secondary),
            enabled,
            palette,
            cx,
            Self::cancel_scheduled,
        );
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::M))
            .child(
                div()
                    .id("backup-scheduled")
                    .role(Role::Status)
                    .flex_1()
                    .min_w_0()
                    .child(scheduled_line(scheduled)),
            )
            .child(cancel)
            .into_any_element()
    }

    fn question_row(
        &mut self,
        question: &Question,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let enabled = self.backup.busy.is_none();
        let (lines, asked, confirm_label, confirm_kind) = match question {
            Question::Import { preview, .. } => (
                preview_lines(preview),
                IMPORT_QUESTION,
                "Import",
                ButtonKind::Primary,
            ),
            Question::Reset => (Vec::new(), RESET_QUESTION, "Reset", ButtonKind::Danger),
        };
        let keep = self.backup_button(
            Spec(KEEP_FOCUS, "Cancel", ButtonKind::Quiet),
            true,
            palette,
            cx,
            Self::keep_settings,
        );
        let confirm = self.backup_button(
            Spec(CONFIRM_FOCUS, confirm_label, confirm_kind),
            enabled,
            palette,
            cx,
            Self::confirm,
        );
        let mut summary = div().flex().flex_col().gap(px(spacing::XS));
        for line in lines {
            summary = summary.child(div().child(line));
        }
        div()
            .id("backup-question")
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.keep_settings(cx);
                }
            }))
            .child(summary)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing::M))
                    .child(
                        div()
                            .id("backup-question-text")
                            .role(Role::Alert)
                            .flex_1()
                            .min_w_0()
                            .child(asked),
                    )
                    .child(keep)
                    .child(confirm),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
