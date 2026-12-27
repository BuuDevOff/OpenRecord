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

use crate::views::settings::page::{section_title, settings_panel};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, KeyDownEvent, Role};
use openrecord_application::ports::settings_archive::{
    ExportReport, ImportPreview, PendingSettings, Scheduled, SettingsArchive, SettingsArchiveError,
    SettingsFile, MAX_ARCHIVE_MIB,
};

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{button, ButtonKind};
use crate::locale::{say, say_with, service_words, Key};
use crate::native::file_dialog::{pick_new_path, pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// The section's title.
pub(super) const TITLE: Key = Key::BackupTitle;

/// What the section says first.
pub(super) const INTRO: Key = Key::BackupIntro;

/// The question before an import is scheduled.
pub(super) const IMPORT_QUESTION: Key = Key::BackupImportQuestion;

/// The question before a reset is scheduled.
pub(super) const RESET_QUESTION: Key = Key::BackupResetQuestion;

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
    /// The message saying the action failed, with why.
    fn failed(self, why: &str) -> String {
        let key = match self {
            Self::Export => Key::BackupExportFailed,
            Self::Import => Key::BackupImportFailed,
            Self::Reset => Key::BackupResetFailed,
            Self::Cancel => Key::BackupCancelFailed,
        };
        say_with(key, &[("why", why)])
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

/// The name of `file` inside a sentence.
fn noun_key(file: SettingsFile) -> Key {
    match file {
        SettingsFile::Preferences => Key::BackupPreferences,
        SettingsFile::Workspace => Key::BackupWorkspace,
        SettingsFile::Scenes => Key::BackupScenes,
        SettingsFile::SceneCollections => Key::BackupCollections,
        SettingsFile::AudioRouting => Key::BackupAudio,
        SettingsFile::Destinations => Key::BackupDestinations,
    }
}

/// `files` as words inside a sentence: "preferences, scenes and
/// destinations".
pub(super) fn listed(files: &[SettingsFile]) -> String {
    let nouns: Vec<&str> = files.iter().map(|file| say(noun_key(*file))).collect();
    match nouns.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => say_with(
            Key::BackupListLast,
            &[("first", &first.join(", ")), ("last", last)],
        ),
    }
}

/// Why an archive was refused, or a change could not be made, as a
/// sentence: by the variant of the error, whose own words are English and
/// for the log (ADR-0294).
pub(super) fn why(error: &SettingsArchiveError) -> String {
    let of = |key: Key, file: SettingsFile| say_with(key, &[("file", say(noun_key(file)))]);
    let key = match error {
        SettingsArchiveError::Unavailable => Key::BackupWhyUnavailable,
        SettingsArchiveError::Unreadable => Key::BackupWhyUnreadable,
        SettingsArchiveError::NotArchive => Key::BackupWhyNotArchive,
        SettingsArchiveError::TooLarge => {
            return say_with(
                Key::BackupWhyTooLarge,
                &[("max", &MAX_ARCHIVE_MIB.to_string())],
            );
        }
        SettingsArchiveError::NewerArchive { found, supported } => {
            return say_with(
                Key::BackupWhyNewer,
                &[
                    ("found", &found.to_string()),
                    ("supported", &supported.to_string()),
                ],
            );
        }
        SettingsArchiveError::Damaged => Key::BackupWhyDamaged,
        SettingsArchiveError::Empty => Key::BackupWhyEmpty,
        SettingsArchiveError::NewerFile(file) => return of(Key::BackupWhyNewerFile, *file),
        SettingsArchiveError::UnsupportedFile(file) => {
            return of(Key::BackupWhyUnsupportedFile, *file);
        }
        SettingsArchiveError::DamagedFile(file) => return of(Key::BackupWhyDamagedFile, *file),
        SettingsArchiveError::NothingToExport => Key::BackupWhyNothing,
        SettingsArchiveError::SettingsUnreadable => Key::BackupWhySettings,
        SettingsArchiveError::InsideSettingsFolder => Key::BackupWhyInside,
        SettingsArchiveError::Unwritable => Key::BackupWhyUnwritable,
    };
    say(key).to_owned()
}

/// What the section says under its intro: the secrets an archive never
/// holds, those the port names (`NOT_INCLUDED`).
pub(super) fn secrets_note() -> &'static str {
    say(Key::BackupSecrets)
}

/// What the section says once an archive is written.
pub(super) fn export_notice(report: &ExportReport) -> String {
    let mut parts = vec![say_with(
        Key::BackupExported,
        &[("files", &listed(&report.files))],
    )];
    if report.destinations > 0 {
        parts.push(say(Key::BackupExportedNoKeys).to_owned());
    }
    if !report.left_out.is_empty() {
        parts.push(say_with(
            Key::BackupLeftOut,
            &[("files", &listed(&report.left_out))],
        ));
    }
    parts.join(" ")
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
        lines.push(say_with(
            Key::BackupReplaces,
            &[("files", &listed(&replaced))],
        ));
    }
    if !added.is_empty() {
        lines.push(say_with(Key::BackupAdds, &[("files", &listed(&added))]));
    }
    if !preview.kept.is_empty() {
        lines.push(say_with(
            Key::BackupLeaves,
            &[("files", &listed(&preview.kept))],
        ));
    }
    match preview.destinations {
        0 => {}
        1 => lines.push(say(Key::BackupOneKeyless).to_owned()),
        count => lines.push(say_with(
            Key::BackupManyKeyless,
            &[("count", &count.to_string())],
        )),
    }
    match preview.keys_deleted {
        0 => {}
        1 => lines.push(say(Key::BackupOneKeyDeleted).to_owned()),
        count => lines.push(say_with(
            Key::BackupManyKeysDeleted,
            &[("count", &count.to_string())],
        )),
    }
    lines
}

/// What the section says about the change waiting for the next start.
pub(super) fn scheduled_line(scheduled: &Scheduled) -> String {
    match scheduled {
        Scheduled::Import(files) => {
            say_with(Key::BackupImportWaiting, &[("files", &listed(files))])
        }
        Scheduled::Reset(_) => say(Key::BackupResetWaiting).to_owned(),
    }
}

/// What the section says about the last outcome.
pub(super) fn notice_text(notice: &Notice) -> String {
    match notice {
        Notice::Exported(report) => export_notice(report),
        Notice::Cancelled => say(Key::BackupCancelled).to_owned(),
        Notice::Failed(action, error) => action.failed(&why(error)),
        Notice::NoDialog(action) => action.failed(say(Key::BackupNoDialog)),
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
        let picked = pick_path(OpenRequest::file(say(Key::BackupImport)), cx);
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
        let mut panel = settings_panel(palette)
            .child(section_title(say(TITLE), None, palette))
            .child(div().child(say(INTRO)))
            .child(note(secrets_note(), palette));
        let unavailable = cx.try_global::<UiServices>().map_or(Some(""), |services| {
            services.settings_archive.unavailable_reason()
        });

        if let Some(reason) = unavailable.filter(|reason| !reason.is_empty()) {
            panel = panel.child(note(service_words(reason), palette));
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
            say(Key::BackupExporting)
        } else {
            say(Key::BackupExport)
        };
        let import_label = if busy == Some(Action::Import) {
            say(Key::BackupChecking)
        } else {
            say(Key::BackupImportSettings)
        };
        let reset_label = if busy == Some(Action::Reset) {
            say(Key::BackupResetting)
        } else {
            say(Key::BackupResetAsk)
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
            Scheduled::Import(_) => say(Key::BackupCancelImport),
            Scheduled::Reset(_) => say(Key::BackupCancelReset),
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
        let (lines, asked, confirm, confirm_kind) = match question {
            Question::Import { preview, .. } => (
                preview_lines(preview),
                IMPORT_QUESTION,
                Key::BackupImport,
                ButtonKind::Primary,
            ),
            Question::Reset => (
                Vec::new(),
                RESET_QUESTION,
                Key::BackupReset,
                ButtonKind::Danger,
            ),
        };
        let keep = self.backup_button(
            Spec(KEEP_FOCUS, say(Key::BackupCancel), ButtonKind::Quiet),
            true,
            palette,
            cx,
            Self::keep_settings,
        );
        let confirm = self.backup_button(
            Spec(CONFIRM_FOCUS, say(confirm), confirm_kind),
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
                            .child(say(asked)),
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
