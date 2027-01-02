//! The recovery report's state in the view, and what it shows: plain data,
//! tested without a window.
//!
//! The view reads the status from the port and applies it here; a repair
//! or a removal is begun here first, so its row shows the step at once,
//! and finished with the status read after it. A read made before or
//! during a step never replaces the one read after it.
//!
//! Two questions can be asked at the foot of the report, one at a time:
//! before an original is removed, and before a recording nothing can be
//! recovered from is dismissed (ADR-0126). Keep is the first answer of
//! both.

use openrecord_application::ports::recovery::{
    plain_bytes, plain_duration, SessionStatus, UnrecoverableReason,
};
use openrecord_application::ports::startup_recovery::{
    ConfirmedDismissal, ConfirmedRemoval, CopiesFolderProblem, CopyPlace, MissingEnd,
    RecordingChoices, RecordingKey, RecoveryActionError, RecoveryItem, RecoveryList,
    RecoveryStatus, RecoveryStep, RepairedCopy,
};

use crate::components::StatusTone;
use crate::locale::{fill, text, Key, Language, Reason};

/// The recovery report as the view knows it.
#[derive(Debug, Default)]
pub(super) struct RecoveryUi {
    /// Last status read; `None` until the first answer.
    pub status: Option<RecoveryStatus>,
    /// The recording whose repair or removal this view started and that
    /// has not returned yet.
    pub pending: Option<RecordingKey>,
    /// A new scan of the folder this view started has not returned yet.
    pub rescanning: bool,
    /// Whether the report is open under the notice.
    pub open: bool,
    /// The notice was hidden until Open Record starts again.
    pub hidden: bool,
    /// The removal question shown, with what it says.
    pub confirming: Option<ConfirmedRemoval>,
    /// The dismissal question shown, with the recording it names.
    pub dismissing: Option<ConfirmedDismissal>,
    /// What the listed recordings offer besides their status, read with
    /// it.
    pub choices: Vec<RecordingChoices>,
    /// The repair in flight copies the confirmed part only.
    pub confirmed_repair: Option<RecordingKey>,
    /// Bumped when a step begins and when it returns. A read remembers
    /// this count, so a read made before or during a step is dropped.
    pub actions: u64,
    /// Why the last step was refused, in the port's words: the sentence
    /// around it is said in the language of the moment it is drawn.
    pub refused: Option<String>,
}

/// The line at the top of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Notice {
    pub tone: StatusTone,
    pub text: String,
    /// Whether it opens the report.
    pub review: bool,
}

/// What a row's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RowAction {
    /// Copy the recording to a new file, first or again, with the label
    /// of its key.
    Repair(Key),
    /// Ask before removing the original.
    Remove,
    /// Keep a whole recording as it is: check it, then remove its journal.
    Keep,
    /// Copy only the part the journal confirms as saved to disk.
    RepairConfirmed,
    /// Ask before dismissing a recording nothing can be recovered from.
    Dismiss,
    /// A step of this row runs; the button says which, with the label of
    /// its key, and does nothing.
    Working(Key),
}

/// One recording in the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub key: RecordingKey,
    pub name: String,
    pub tone: StatusTone,
    /// Where it stands, as a sentence.
    pub state: String,
    /// What the scan found, one sentence each; none once it is removed.
    pub details: Vec<String>,
    pub action: Option<RowAction>,
    /// A second button: keeping a whole recording as it is instead of
    /// copying it.
    pub alternative: Option<RowAction>,
    /// A third button: copying only the part confirmed as saved to disk.
    pub extra: Option<RowAction>,
    /// Whether the buttons can be used now: not while another step runs.
    pub enabled: bool,
    /// The removal or dismissal question, while it is asked.
    pub question: Option<String>,
    /// The question asked is the dismissal one.
    pub dismissing: bool,
}

/// Whether `status` will not change without an action: the startup
/// scan is over, or there is nothing to scan.
pub(super) fn settled(status: &RecoveryStatus) -> bool {
    !matches!(
        status,
        RecoveryStatus::NotScanned | RecoveryStatus::Scanning
    )
}

impl RecoveryUi {
    /// The recordings of the last scan, once it finished.
    pub fn list(&self) -> Option<&RecoveryList> {
        match &self.status {
            Some(RecoveryStatus::Scanned(list)) => Some(list),
            _ => None,
        }
    }

    /// What `key` offers besides its status.
    fn choices(&self, key: RecordingKey) -> Option<&RecordingChoices> {
        self.choices.iter().find(|choices| choices.key == key)
    }

    /// Keep what the listed recordings offer, read with the status.
    /// Returns whether it changed.
    pub fn set_choices(&mut self, choices: Vec<RecordingChoices>) -> bool {
        if self.choices == choices {
            return false;
        }
        self.choices = choices;
        true
    }

    /// The recording a question is asked about.
    pub fn asked(&self) -> Option<RecordingKey> {
        self.confirming
            .as_ref()
            .map(|asked| asked.key)
            .or_else(|| self.dismissing.as_ref().map(|asked| asked.key))
    }

    /// Drop any question asked.
    fn drop_questions(&mut self) {
        self.confirming = None;
        self.dismissing = None;
    }

    fn item(&self, key: RecordingKey) -> Option<&RecoveryItem> {
        self.list()?.recordings.iter().find(|item| item.key == key)
    }

    fn item_mut(&mut self, key: RecordingKey) -> Option<&mut RecoveryItem> {
        match &mut self.status {
            Some(RecoveryStatus::Scanned(list)) => {
                list.recordings.iter_mut().find(|item| item.key == key)
            }
            _ => None,
        }
    }

    /// Whether a scan, a repair or a removal runs.
    pub fn busy(&self) -> bool {
        self.rescanning || self.pending.is_some() || self.list().is_some_and(RecoveryList::busy)
    }

    /// Whether the folder can be checked again now: a scan finished or
    /// failed, and no step runs.
    pub fn can_rescan(&self) -> bool {
        !self.busy()
            && matches!(
                self.status,
                Some(RecoveryStatus::Scanned(_) | RecoveryStatus::ScanFailed { .. })
            )
    }

    /// Begin checking the folder again. The list stays shown until the
    /// scan returns, with new keys; a question asked goes away. Returns
    /// `false` when it cannot run now.
    pub fn begin_rescan(&mut self) -> bool {
        if !self.can_rescan() {
            return false;
        }
        self.rescanning = true;
        self.drop_questions();
        self.refused = None;
        self.actions += 1;
        true
    }

    /// Apply `status`, read when the count was `actions`. Returns whether
    /// what is shown changed.
    pub fn apply_refresh(&mut self, actions: u64, status: RecoveryStatus) -> bool {
        if actions != self.actions || self.status.as_ref() == Some(&status) {
            return false;
        }
        self.status = Some(status);
        true
    }

    /// Begin repairing `key`. Returns `false` when it cannot be repaired
    /// now.
    pub fn begin_repair(&mut self, key: RecordingKey) -> bool {
        if self.busy() {
            return false;
        }
        let Some(item) = self.item_mut(key) else {
            return false;
        };
        if !item.repairable || !open_to_choice(&item.step) {
            return false;
        }
        item.step = RecoveryStep::Repairing;
        self.pending = Some(key);
        self.confirmed_repair = None;
        self.drop_questions();
        self.refused = None;
        self.actions += 1;
        true
    }

    /// Begin copying only the part of `key` its journal confirms as saved
    /// to disk. Returns `false` when it offers no such part now.
    pub fn begin_repair_confirmed(&mut self, key: RecordingKey) -> bool {
        if self
            .choices(key)
            .is_none_or(|choices| choices.confirmed_part.is_none())
        {
            return false;
        }
        if !self.begin_repair(key) {
            return false;
        }
        self.confirmed_repair = Some(key);
        true
    }

    /// Begin keeping the whole recording `key` as it is. Returns `false`
    /// when it cannot be kept now.
    pub fn begin_keep(&mut self, key: RecordingKey) -> bool {
        if self.busy() {
            return false;
        }
        let Some(item) = self.item_mut(key) else {
            return false;
        };
        if !keeps_as_is(item) {
            return false;
        }
        item.step = RecoveryStep::Keeping;
        self.pending = Some(key);
        self.drop_questions();
        self.refused = None;
        self.actions += 1;
        true
    }

    /// Ask whether to remove the original of `key`. Nothing is removed
    /// until the answer. Returns `false` when it has no checked copy.
    pub fn ask_removal(&mut self, key: RecordingKey) -> bool {
        if self.busy() {
            return false;
        }
        let Some(copy) = self.item(key).and_then(|item| checked_copy(&item.step)) else {
            return false;
        };
        let removal = ConfirmedRemoval {
            key,
            copy: copy.name.clone(),
            partial: copy.is_partial(),
        };
        self.drop_questions();
        self.confirming = Some(removal);
        self.refused = None;
        true
    }

    /// Ask whether to dismiss `key`, a recording nothing can be recovered
    /// from. Nothing is written until the answer. Returns `false` when it
    /// cannot be dismissed now.
    pub fn ask_dismissal(&mut self, key: RecordingKey) -> bool {
        if self.busy() {
            return false;
        }
        let Some(item) = self.item(key) else {
            return false;
        };
        if !self.dismisses(item) {
            return false;
        }
        let dismissal = ConfirmedDismissal {
            key,
            name: item.name.clone(),
        };
        self.drop_questions();
        self.dismissing = Some(dismissal);
        self.refused = None;
        true
    }

    /// The user confirmed the dismissal question shown: begin it.
    pub fn confirm_dismissal(&mut self) -> Option<ConfirmedDismissal> {
        if self.busy() {
            return None;
        }
        let dismissal = self.dismissing.take()?;
        let item = self.item_mut(dismissal.key)?;
        if !dismissable_step(&item.step) {
            return None;
        }
        item.step = RecoveryStep::Dismissing;
        self.pending = Some(dismissal.key);
        self.actions += 1;
        Some(dismissal)
    }

    /// Whether `item` can be dismissed now.
    fn dismisses(&self, item: &RecoveryItem) -> bool {
        dismissable_step(&item.step)
            && self
                .choices(item.key)
                .is_some_and(|choices| choices.dismiss)
    }

    /// Keep the original, or the recording listed: the question goes
    /// away. Returns whether one was asked.
    pub fn keep(&mut self) -> bool {
        let asked = self.asked().is_some();
        self.drop_questions();
        asked
    }

    /// The user confirmed the question shown: begin the removal it names.
    pub fn confirm_removal(&mut self) -> Option<ConfirmedRemoval> {
        if self.busy() {
            return None;
        }
        let removal = self.confirming.take()?;
        let item = self.item_mut(removal.key)?;
        let copy = checked_copy(&item.step)?.clone();
        item.step = RecoveryStep::Removing(copy);
        self.pending = Some(removal.key);
        self.actions += 1;
        Some(removal)
    }

    /// The step in flight returned `result`; `status` was read after it.
    /// A failed repair or removal is part of the status; an `Err` means
    /// the step was refused and nothing was done.
    pub fn finish(&mut self, result: Result<(), RecoveryActionError>, status: RecoveryStatus) {
        self.actions += 1;
        self.pending = None;
        self.confirmed_repair = None;
        self.rescanning = false;
        self.status = Some(status);
        self.refused = result.err().map(|error| error.to_string());
    }

    /// Show `status`, read after a scan started outside the report, such
    /// as Settings > Recovery's Scan now. The new list gives new keys, so
    /// a question about the earlier one is dropped, and the notice shows
    /// again even if it was hidden: the user asked to look. Returns
    /// `false`, changing nothing, while a step of the report runs: its
    /// own read after it comes next.
    pub fn show_outside_scan(&mut self, status: RecoveryStatus) -> bool {
        if self.rescanning || self.pending.is_some() {
            return false;
        }
        self.actions += 1;
        self.status = Some(status);
        self.hidden = false;
        self.refused = None;
        self.drop_questions();
        true
    }

    /// Why the last step was refused, as a sentence in `language`.
    pub fn refusal(&self, language: Language) -> Option<String> {
        self.refused
            .as_deref()
            .map(|error| fill(Key::RecoveryRefused, language, &[("error", error)]))
    }

    /// Open or close the report.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if !self.open {
            self.drop_questions();
        }
    }

    /// Hide the notice and the report until Open Record starts again.
    pub fn hide(&mut self) {
        self.hidden = true;
        self.open = false;
        self.drop_questions();
    }

    /// Escape: drop the question, else close the report. Returns whether
    /// it did anything.
    pub fn escape(&mut self) -> bool {
        if self.keep() {
            return true;
        }
        if self.open {
            self.open = false;
            return true;
        }
        false
    }

    /// The notice, when there is anything to say, in `language`.
    pub fn notice(&self, language: Language) -> Option<Notice> {
        if self.hidden {
            return None;
        }
        match self.status.as_ref()? {
            RecoveryStatus::ScanFailed { reason } => Some(Notice {
                tone: StatusTone::Warning,
                text: fill(
                    Key::RecoveryScanFailed,
                    language,
                    &[("reason", reason.as_str())],
                ),
                review: false,
            }),
            RecoveryStatus::Scanned(list) if !list.recordings.is_empty() => {
                let open = list
                    .recordings
                    .iter()
                    .filter(|item| !settled_step(&item.step))
                    .count();
                let copied = list
                    .recordings
                    .iter()
                    .any(|item| matches!(item.step, RecoveryStep::Removed { .. }));
                let kept = list
                    .recordings
                    .iter()
                    .any(|item| item.step == RecoveryStep::Kept);
                let (tone, key) = match open {
                    0 if copied => (StatusTone::Neutral, Key::RecoveryDoneCopies),
                    0 if kept => (StatusTone::Neutral, Key::RecoveryDoneKept),
                    0 => (StatusTone::Neutral, Key::RecoveryDoneDismissed),
                    1 => (StatusTone::Warning, Key::RecoveryNeedsOne),
                    _ => (StatusTone::Warning, Key::RecoveryNeedsMany),
                };
                let text = fill(key, language, &[("count", &open.to_string())]);
                Some(Notice {
                    tone,
                    text,
                    review: true,
                })
            }
            _ => None,
        }
    }

    /// The report's rows, said in `language`.
    pub fn rows(&self, language: Language) -> Vec<Row> {
        let Some(list) = self.list() else {
            return Vec::new();
        };
        let enabled = !self.busy();
        list.recordings
            .iter()
            .map(|item| {
                let choices = self.choices(item.key);
                let offers = Offers {
                    dismiss: choices.is_some_and(|choices| choices.dismiss),
                    confirmed: self.confirmed_repair == Some(item.key),
                };
                let (tone, state, action) = describe(item, offers, language);
                let removal = self
                    .confirming
                    .as_ref()
                    .filter(|asked| asked.key == item.key)
                    .and_then(|_| checked_copy(&item.step))
                    .map(|copy| question(&item.name, copy, language));
                let dismissal = self
                    .dismissing
                    .as_ref()
                    .filter(|asked| asked.key == item.key)
                    .map(|_| dismissal_question(item, language));
                let dismissing = dismissal.is_some();
                let question = removal.or(dismissal);
                let confirmed_part =
                    choices.is_some_and(|choices| choices.confirmed_part.is_some());
                let extra = (item.repairable && open_to_choice(&item.step) && confirmed_part)
                    .then_some(RowAction::RepairConfirmed);
                Row {
                    key: item.key,
                    name: item.name.clone(),
                    tone,
                    state,
                    details: if settled_step(&item.step) {
                        Vec::new()
                    } else {
                        item.details.clone()
                    },
                    action,
                    alternative: keeps_as_is(item).then_some(RowAction::Keep),
                    extra,
                    enabled,
                    question,
                    dismissing,
                }
            })
            .collect()
    }
}

/// Whether the user can still choose what to do with a recording: nothing
/// was done, or the last step failed and left it as it was.
fn open_to_choice(step: &RecoveryStep) -> bool {
    matches!(
        step,
        RecoveryStep::Found | RecoveryStep::RepairFailed { .. } | RecoveryStep::KeepFailed { .. }
    )
}

/// Whether `item` is a whole recording that can be kept as it is now.
fn keeps_as_is(item: &RecoveryItem) -> bool {
    item.status == SessionStatus::Whole && open_to_choice(&item.step)
}

/// Whether a recording nothing can be recovered from can still be
/// dismissed: nothing was done, or the last try failed.
fn dismissable_step(step: &RecoveryStep) -> bool {
    matches!(
        step,
        RecoveryStep::Found | RecoveryStep::DismissFailed { .. }
    )
}

/// Whether nothing is left to do for a recording: its original was
/// removed, it was kept as it is, or it was dismissed.
fn settled_step(step: &RecoveryStep) -> bool {
    matches!(
        step,
        RecoveryStep::Removed { .. } | RecoveryStep::Kept | RecoveryStep::Dismissed
    )
}

/// What a row offers besides what its status tells.
#[derive(Debug, Clone, Copy)]
struct Offers {
    /// It can be dismissed.
    dismiss: bool,
    /// The repair in flight copies the confirmed part only.
    confirmed: bool,
}

/// The checked copy of a recording whose original may be removed.
fn checked_copy(step: &RecoveryStep) -> Option<&RepairedCopy> {
    match step {
        RecoveryStep::Repaired(copy) | RecoveryStep::RemoveFailed { copy, .. } => Some(copy),
        _ => None,
    }
}

/// How a row reads at a glance, where it stands, and what it offers, in
/// `language`.
fn describe(
    item: &RecoveryItem,
    offers: Offers,
    language: Language,
) -> (StatusTone, String, Option<RowAction>) {
    let say = |key| text(key, language).to_owned();
    let reason_in = |key, reason: &str| fill(key, language, &[("reason", reason)]);
    match &item.step {
        RecoveryStep::Found => (
            if item.repairable || item.status == UNREAD {
                StatusTone::Warning
            } else {
                StatusTone::Neutral
            },
            found(item.status, language),
            if item.repairable {
                Some(RowAction::Repair(Key::RecoveryRepair))
            } else {
                offers.dismiss.then_some(RowAction::Dismiss)
            },
        ),
        RecoveryStep::Repairing if offers.confirmed => (
            StatusTone::Accent,
            say(Key::RecoveryRepairingConfirmed),
            Some(RowAction::Working(Key::RecoveryRepairing)),
        ),
        RecoveryStep::Repairing => (
            StatusTone::Accent,
            say(Key::RecoveryRepairingComplete),
            Some(RowAction::Working(Key::RecoveryRepairing)),
        ),
        RecoveryStep::Repaired(copy) => (
            StatusTone::Neutral,
            repaired(copy, language),
            Some(RowAction::Remove),
        ),
        RecoveryStep::RepairFailed { reason } => (
            StatusTone::Danger,
            reason_in(Key::RecoveryRepairFailed, reason),
            Some(RowAction::Repair(Key::RecoveryTryAgain)),
        ),
        RecoveryStep::Removing(_) => (
            StatusTone::Accent,
            say(Key::RecoveryRemovingOriginal),
            Some(RowAction::Working(Key::RecoveryRemoving)),
        ),
        RecoveryStep::RemoveFailed { copy, reason } => (
            StatusTone::Danger,
            fill(
                Key::RecoveryRemoveFailed,
                language,
                &[("reason", reason.as_str()), ("copy", copy.name.as_str())],
            ),
            Some(RowAction::Remove),
        ),
        RecoveryStep::Removed { copy } => (
            StatusTone::Neutral,
            fill(Key::RecoveryRemoved, language, &[("copy", copy.as_str())]),
            None,
        ),
        RecoveryStep::Keeping => (
            StatusTone::Accent,
            say(Key::RecoveryKeepingCheck),
            Some(RowAction::Working(Key::RecoveryKeeping)),
        ),
        RecoveryStep::KeepFailed { reason } => (
            StatusTone::Danger,
            reason_in(Key::RecoveryKeepFailed, reason),
            item.repairable
                .then_some(RowAction::Repair(Key::RecoveryRepair)),
        ),
        RecoveryStep::Kept => (StatusTone::Neutral, say(Key::RecoveryKept), None),
        RecoveryStep::Dismissing => (
            StatusTone::Accent,
            say(Key::RecoveryDismissingNote),
            Some(RowAction::Working(Key::RecoveryDismissing)),
        ),
        RecoveryStep::DismissFailed { reason } => (
            StatusTone::Danger,
            reason_in(Key::RecoveryDismissFailed, reason),
            Some(RowAction::Dismiss),
        ),
        RecoveryStep::Dismissed => (StatusTone::Neutral, say(Key::RecoveryDismissed), None),
    }
}

/// A recording that is there and could not be read: open in another
/// program, or on a failing drive. It may be whole.
const UNREAD: SessionStatus = SessionStatus::Unrecoverable(UnrecoverableReason::Unreadable);

/// What the scan found, as a sentence in `language`. A status the view
/// has no sentence for is said in the port's words.
fn found(status: SessionStatus, language: Language) -> String {
    match status {
        SessionStatus::Whole => text(Key::RecoveryFoundWhole, language).to_owned(),
        SessionStatus::Recoverable => text(Key::RecoveryFoundRecoverable, language).to_owned(),
        UNREAD => text(Key::RecoveryFoundUnreadable, language).to_owned(),
        SessionStatus::Unrecoverable(reason) => fill(
            Key::RecoveryFoundUnrecoverable,
            language,
            &[("reason", &reason.to_string())],
        ),
        SessionStatus::NewerVersion { .. } => text(Key::RecoveryFoundNewer, language).to_owned(),
        other => sentence(&Reason::from(other.to_string()).said_in(language)),
    }
}

/// `clause` as a sentence: a capital first letter and a full stop.
fn sentence(clause: &str) -> String {
    let mut chars = clause.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), chars.as_str())
    })
}

/// What a checked copy holds, for its row, in `language`.
fn repaired(copy: &RepairedCopy, language: Language) -> String {
    let kept = language.number(plain_duration(copy.kept));
    let said = match &copy.missing {
        None => fill(
            Key::RecoveryRepairedWhole,
            language,
            &[("copy", &copy.name), ("kept", &kept)],
        ),
        Some(missing) => fill(
            Key::RecoveryRepairedPartial,
            language,
            &[
                ("copy", &copy.name),
                ("kept", &kept),
                ("missing", &missing_end(missing, language)),
            ],
        ),
    };
    match place(copy.place) {
        Some(place) => format!("{said} {}", text(place, language)),
        None => said,
    }
}

/// Where a copy is, unless it is next to its recording because no folder
/// is chosen for copies (ADR-0344).
fn place(place: CopyPlace) -> Option<Key> {
    match place {
        CopyPlace::BesideRecording => None,
        CopyPlace::ChosenFolder => Some(Key::RecoveryCopyChosen),
        CopyPlace::BesideInstead(problem) => Some(match problem {
            CopiesFolderProblem::Missing => Key::RecoveryCopyMissing,
            CopiesFolderProblem::Full => Key::RecoveryCopyFull,
            CopiesFolderProblem::Unusable => Key::RecoveryCopyUnusable,
        }),
    }
}

/// The question asked before the original `name` is removed, saying
/// plainly when its copy is partial, in `language`.
fn question(name: &str, copy: &RepairedCopy, language: Language) -> String {
    match &copy.missing {
        None => fill(
            Key::RecoveryRemoveQuestionWhole,
            language,
            &[("name", name), ("copy", &copy.name)],
        ),
        Some(missing) => fill(
            Key::RecoveryRemoveQuestionPartial,
            language,
            &[
                ("name", name),
                ("copy", &copy.name),
                ("kept", &language.number(plain_duration(copy.kept))),
                ("missing", &missing_end(missing, language)),
            ],
        ),
    }
}

/// The question asked before the recording `item` is dismissed, in
/// `language`.
fn dismissal_question(item: &RecoveryItem, language: Language) -> String {
    let question = if item.status == UNREAD {
        Key::RecoveryDismissUnreadQuestion
    } else {
        Key::RecoveryDismissQuestion
    };
    fill(question, language, &[("name", &item.name)])
}

/// The end a copy lacks, such as "at least 0.3 s at the end (85 KB)".
fn missing_end(missing: &MissingEnd, language: Language) -> String {
    let what = missing.at_least.map_or_else(
        || text(Key::RecoveryCutEnd, language).to_owned(),
        |at_least| {
            fill(
                Key::RecoveryAtLeastEnd,
                language,
                &[("duration", &language.number(plain_duration(at_least)))],
            )
        },
    );
    if missing.bytes == 0 {
        what
    } else {
        format!("{what} ({})", language.number(plain_bytes(missing.bytes)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn key(index: u32) -> RecordingKey {
        RecordingKey { scan: 1, index }
    }

    fn item(index: u32, name: &str, status: SessionStatus) -> RecoveryItem {
        RecoveryItem {
            key: key(index),
            name: name.into(),
            status,
            details: vec!["Can be kept: 4.0 s in 2 fragments, 1.2 MB.".into()],
            repairable: status.is_repairable(),
            step: RecoveryStep::Found,
        }
    }

    /// An interrupted recording and one where nothing can be recovered.
    fn scanned() -> RecoveryStatus {
        RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![
                item(0, "cut.mp4", SessionStatus::Recoverable),
                item(
                    1,
                    "empty.mp4",
                    SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
                ),
            ],
            leftovers: 0,
        })
    }

    fn with_step(status: &RecoveryStatus, index: u32, step: RecoveryStep) -> RecoveryStatus {
        let mut status = status.clone();
        if let RecoveryStatus::Scanned(list) = &mut status {
            list.recordings[index as usize].step = step;
        }
        status
    }

    fn partial() -> RepairedCopy {
        RepairedCopy {
            name: "cut.recovered.mp4".into(),
            kept: Duration::from_secs(4),
            missing: Some(MissingEnd {
                at_least: Some(Duration::from_millis(300)),
                bytes: 85_000,
            }),
            place: CopyPlace::BesideRecording,
        }
    }

    fn full() -> RepairedCopy {
        RepairedCopy {
            missing: None,
            ..partial()
        }
    }

    #[test]
    fn a_copy_says_where_it_went_when_a_folder_is_chosen_for_copies() {
        let said = |place, language| repaired(&RepairedCopy { place, ..full() }, language);
        let beside = said(CopyPlace::BesideRecording, Language::English);
        assert!(beside.ends_with("holds all of it: 4.0 s."), "{beside}");
        for (place, words) in [
            (
                CopyPlace::ChosenFolder,
                "It is in the folder for repaired copies.",
            ),
            (
                CopyPlace::BesideInstead(CopiesFolderProblem::Missing),
                "was not found, so it is next to the recording.",
            ),
            (
                CopyPlace::BesideInstead(CopiesFolderProblem::Full),
                "has too little room, so it is next to the recording.",
            ),
            (
                CopyPlace::BesideInstead(CopiesFolderProblem::Unusable),
                "could not be written to, so it is next to the recording.",
            ),
        ] {
            let english = said(place, Language::English);
            assert!(english.starts_with(&beside), "{english}");
            assert!(english.ends_with(words), "{english}");
            assert!(said(place, Language::French).contains("dossier des copies réparées"));
        }
    }

    fn shown(status: RecoveryStatus) -> RecoveryUi {
        let mut ui = RecoveryUi::default();
        assert!(ui.apply_refresh(0, status));
        ui
    }

    fn row(ui: &RecoveryUi, index: usize) -> Row {
        ui.rows(Language::English).swap_remove(index)
    }

    #[test]
    fn a_scan_made_outside_the_report_is_shown_unless_a_step_runs() {
        let mut ui = shown(scanned());
        ui.set_choices(vec![RecordingChoices {
            key: key(1),
            dismiss: true,
            confirmed_part: None,
        }]);
        assert!(ui.ask_dismissal(key(1)));
        let before = ui.actions;
        let found = RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![item(0, "cut.mp4", SessionStatus::Recoverable)],
            leftovers: 0,
        });
        assert!(ui.show_outside_scan(found.clone()));
        assert_eq!(ui.status, Some(found.clone()));
        assert_eq!(
            ui.dismissing, None,
            "the question was about the earlier list"
        );
        assert!(ui.actions > before, "a read made before it is dropped");

        ui.hide();
        assert!(ui.notice(Language::English).is_none());
        assert!(ui.show_outside_scan(found.clone()));
        assert!(!ui.hidden, "the user asked to look, so the notice shows");
        assert!(ui.notice(Language::English).is_some());

        // While the report's own scan runs, its read after it comes next.
        assert!(ui.begin_rescan());
        assert!(!ui.show_outside_scan(scanned()));
        assert_eq!(ui.status, Some(found));
    }

    #[test]
    fn nothing_found_shows_nothing() {
        let mut ui = RecoveryUi::default();
        assert_eq!(ui.notice(Language::English), None);
        for status in [
            RecoveryStatus::Unavailable {
                reason: "Recovery is not available in this build.".into(),
            },
            RecoveryStatus::NotScanned,
            RecoveryStatus::Scanning,
            RecoveryStatus::Scanned(RecoveryList::default()),
        ] {
            ui.apply_refresh(ui.actions, status);
            assert_eq!(ui.notice(Language::English), None);
            assert_eq!(ui.rows(Language::English), Vec::new());
        }
        assert!(!settled(&RecoveryStatus::Scanning));
        assert!(settled(&RecoveryStatus::Scanned(RecoveryList::default())));
    }

    #[test]
    fn a_scan_that_fails_says_why_without_a_report() {
        let ui = shown(RecoveryStatus::ScanFailed {
            reason: "the folder \"Open Record\" could not be read (permission denied)".into(),
        });
        assert_eq!(
            ui.notice(Language::English),
            Some(Notice {
                tone: StatusTone::Warning,
                text: "Could not check earlier recordings: the folder \"Open Record\" could \
                       not be read (permission denied)."
                    .into(),
                review: false,
            })
        );
    }

    #[test]
    fn found_recordings_are_listed_with_their_state() {
        let mut ui = shown(scanned());
        assert_eq!(
            ui.notice(Language::English),
            Some(Notice {
                tone: StatusTone::Warning,
                text: "2 earlier recordings need attention.".into(),
                review: true,
            })
        );
        let cut = row(&ui, 0);
        assert_eq!(cut.name, "cut.mp4");
        assert_eq!(cut.tone, StatusTone::Warning);
        assert_eq!(
            cut.state,
            "Interrupted. Its complete part can be copied to a new file."
        );
        assert_eq!(cut.details.len(), 1);
        assert_eq!(cut.action, Some(RowAction::Repair(Key::RecoveryRepair)));
        assert!(cut.enabled);
        let empty = row(&ui, 1);
        assert_eq!(empty.tone, StatusTone::Neutral);
        assert_eq!(empty.state, "Nothing can be recovered: the file is empty.");
        assert_eq!(empty.action, None);
        assert!(!ui.begin_repair(key(1)));
        // The report opens and closes; hiding goes until the next start.
        ui.toggle();
        assert!(ui.open);
        assert!(ui.escape());
        assert!(!ui.open);
        assert!(!ui.escape());
        ui.hide();
        assert_eq!(ui.notice(Language::English), None);
    }

    #[test]
    fn a_repair_shows_at_once_and_blocks_other_steps() {
        let mut ui = shown(scanned());
        let before = ui.actions;
        assert!(ui.begin_repair(key(0)));
        let repairing = row(&ui, 0);
        assert_eq!(repairing.tone, StatusTone::Accent);
        assert_eq!(
            repairing.action,
            Some(RowAction::Working(Key::RecoveryRepairing))
        );
        assert!(!repairing.enabled);
        assert!(!ui.begin_repair(key(0)));
        // A read made before the repair began is dropped.
        assert!(!ui.apply_refresh(before, scanned()));
        assert_eq!(ui.pending, Some(key(0)));
    }

    #[test]
    fn a_full_copy_says_it_holds_all_of_the_recording() {
        let mut ui = shown(scanned());
        ui.begin_repair(key(0));
        ui.finish(
            Ok(()),
            with_step(&scanned(), 0, RecoveryStep::Repaired(full())),
        );
        let repaired = row(&ui, 0);
        assert_eq!(
            repaired.state,
            "Repaired. Its copy \"cut.recovered.mp4\" holds all of it: 4.0 s."
        );
        assert_eq!(repaired.action, Some(RowAction::Remove));
        assert!(repaired.enabled);
        assert!(ui.ask_removal(key(0)));
        assert_eq!(
            row(&ui, 0).question.as_deref(),
            Some(
                "Remove the original \"cut.mp4\"? Its copy \"cut.recovered.mp4\" holds all of \
                 it. This cannot be undone."
            )
        );
    }

    #[test]
    fn a_partial_copy_says_so_and_so_does_the_question() {
        let mut ui = shown(with_step(&scanned(), 0, RecoveryStep::Repaired(partial())));
        assert_eq!(
            row(&ui, 0).state,
            "Repaired. Its copy \"cut.recovered.mp4\" is partial, shorter than the recording: \
             it keeps 4.0 s, and at least 0.3 s at the end (85 KB) is missing."
        );
        assert!(ui.ask_removal(key(0)));
        assert_eq!(
            ui.confirming,
            Some(ConfirmedRemoval {
                key: key(0),
                copy: "cut.recovered.mp4".into(),
                partial: true,
            })
        );
        assert_eq!(
            row(&ui, 0).question.as_deref(),
            Some(
                "Remove the original \"cut.mp4\"? Its copy \"cut.recovered.mp4\" is partial, \
                 shorter than the recording: it keeps 4.0 s, and at least 0.3 s at the end \
                 (85 KB) is lost with the original. This cannot be undone."
            )
        );
        // Without a known duration, it still says the end is lost.
        let unknown = RepairedCopy {
            missing: Some(MissingEnd {
                at_least: None,
                bytes: 0,
            }),
            ..partial()
        };
        assert!(
            question("cut.mp4", &unknown, Language::English).contains("and the cut end is lost")
        );
    }

    #[test]
    fn a_failed_repair_keeps_the_original_and_offers_another_try() {
        let mut ui = shown(scanned());
        ui.begin_repair(key(0));
        let failed = RecoveryStep::RepairFailed {
            reason: "not enough free space".into(),
        };
        ui.finish(Ok(()), with_step(&scanned(), 0, failed));
        let row = row(&ui, 0);
        assert_eq!(row.tone, StatusTone::Danger);
        assert_eq!(
            row.state,
            "Could not repair it: not enough free space. The original is kept."
        );
        assert_eq!(row.action, Some(RowAction::Repair(Key::RecoveryTryAgain)));
        assert!(!ui.ask_removal(key(0)));
        assert!(ui.begin_repair(key(0)));
    }

    #[test]
    fn a_refused_step_says_nothing_was_done() {
        let mut ui = shown(scanned());
        ui.begin_repair(key(0));
        ui.finish(Err(RecoveryActionError::InProgress), scanned());
        assert_eq!(
            ui.refusal(Language::English).as_deref(),
            Some("Nothing was done: it is being recorded.")
        );
        assert_eq!(
            row(&ui, 0).state,
            "Interrupted. Its complete part can be copied to a new file."
        );
    }

    #[test]
    fn nothing_is_removed_without_a_confirmation() {
        let mut ui = shown(scanned());
        // No checked copy: no question, nothing to confirm.
        assert!(!ui.ask_removal(key(0)));
        assert_eq!(ui.confirm_removal(), None);
        let repaired = with_step(&scanned(), 0, RecoveryStep::Repaired(partial()));
        ui.apply_refresh(ui.actions, repaired.clone());
        // Asked, then kept: nothing to confirm either.
        assert!(ui.ask_removal(key(0)));
        assert!(ui.keep());
        assert_eq!(ui.confirm_removal(), None);
        // Escape keeps too, and leaves the report open.
        ui.toggle();
        ui.ask_removal(key(0));
        assert!(ui.escape());
        assert_eq!(ui.confirming, None);
        assert!(ui.open);
        assert_eq!(ui.pending, None);
    }

    #[test]
    fn a_confirmed_removal_runs_once_and_ends_removed() {
        let repaired = with_step(&scanned(), 0, RecoveryStep::Repaired(partial()));
        let mut ui = shown(repaired);
        ui.ask_removal(key(0));
        let removal = ui.confirm_removal().unwrap();
        assert_eq!(removal.key, key(0));
        assert!(removal.partial);
        assert_eq!(ui.confirm_removal(), None);
        let removing = row(&ui, 0);
        assert_eq!(removing.state, "Removing the original…");
        assert_eq!(
            removing.action,
            Some(RowAction::Working(Key::RecoveryRemoving))
        );
        assert!(!ui.ask_removal(key(0)));
        let removed = RecoveryStep::Removed {
            copy: "cut.recovered.mp4".into(),
        };
        ui.finish(Ok(()), with_step(&scanned(), 0, removed));
        let done = row(&ui, 0);
        assert_eq!(
            done.state,
            "The original was removed. Its copy \"cut.recovered.mp4\" is kept."
        );
        assert_eq!(done.action, None);
        assert_eq!(done.details, Vec::<String>::new());
        // The empty recording still needs attention.
        assert_eq!(
            ui.notice(Language::English).map(|notice| notice.text),
            Some("1 earlier recording needs attention.".into())
        );
    }

    #[test]
    fn a_refused_removal_keeps_the_copy_and_can_be_asked_again() {
        let failed = RecoveryStep::RemoveFailed {
            copy: full(),
            reason: "\"cut.mp4\" changed a few seconds ago and may still be recording; nothing \
                     was removed"
                .into(),
        };
        let mut ui = shown(with_step(&scanned(), 0, failed));
        let row = row(&ui, 0);
        assert_eq!(row.tone, StatusTone::Danger);
        assert!(row
            .state
            .starts_with("Could not remove the original: \"cut.mp4\" changed"));
        assert!(row
            .state
            .ends_with("Its copy \"cut.recovered.mp4\" is kept."));
        assert_eq!(row.action, Some(RowAction::Remove));
        assert!(ui.ask_removal(key(0)));
        assert_eq!(
            ui.confirm_removal().map(|removal| removal.partial),
            Some(false)
        );
    }

    #[test]
    fn checking_again_blocks_other_steps_and_shows_the_new_list() {
        let mut ui = RecoveryUi::default();
        // Not before the first scan has finished.
        assert!(!ui.can_rescan());
        ui.apply_refresh(ui.actions, RecoveryStatus::Scanning);
        assert!(!ui.begin_rescan());
        ui.apply_refresh(ui.actions, scanned());
        ui.toggle();
        let repaired = with_step(&scanned(), 0, RecoveryStep::Repaired(full()));
        ui.apply_refresh(ui.actions, repaired);
        assert!(ui.ask_removal(key(0)));

        let before = ui.actions;
        assert!(ui.begin_rescan());
        assert!(ui.busy());
        assert_eq!(ui.confirming, None, "the question goes away");
        assert!(!ui.begin_rescan());
        assert!(!ui.begin_repair(key(1)));
        assert!(!ui.ask_removal(key(0)));
        assert!(!row(&ui, 0).enabled);
        // A read made before the scan began is dropped.
        assert!(!ui.apply_refresh(before, scanned()));

        // The new scan finds one recording, under a new key.
        let newer = RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![RecoveryItem {
                key: RecordingKey { scan: 2, index: 0 },
                ..item(0, "later.mp4", SessionStatus::Recoverable)
            }],
            leftovers: 0,
        });
        ui.finish(Ok(()), newer);
        assert!(!ui.rescanning);
        assert!(!ui.busy());
        assert!(ui.open, "the report stays open");
        let rows = ui.rows(Language::English);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "later.mp4");
        assert!(rows[0].enabled);
        assert!(
            !ui.begin_repair(key(0)),
            "keys of the earlier scan are gone"
        );
        assert!(ui.begin_repair(RecordingKey { scan: 2, index: 0 }));
    }

    #[test]
    fn a_failed_scan_can_be_checked_again_and_a_refused_one_says_why() {
        let mut ui = shown(RecoveryStatus::ScanFailed {
            reason: "the folder could not be read".into(),
        });
        assert!(ui.begin_rescan());
        ui.finish(Err(RecoveryActionError::Busy), scanned());
        assert_eq!(
            ui.refusal(Language::English).as_deref(),
            Some("Nothing was done: another recovery step is still running.")
        );
        assert!(ui.can_rescan());
    }

    #[test]
    fn when_every_original_is_removed_the_notice_says_recovery_is_done() {
        let removed = RecoveryStep::Removed {
            copy: "cut.recovered.mp4".into(),
        };
        let only = RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![RecoveryItem {
                step: removed,
                ..item(0, "cut.mp4", SessionStatus::Recoverable)
            }],
            leftovers: 0,
        });
        assert_eq!(
            shown(only).notice(Language::English),
            Some(Notice {
                tone: StatusTone::Neutral,
                text: "Recovery is done. The repaired copies are kept.".into(),
                review: true,
            })
        );
    }

    #[test]
    fn a_whole_recording_offers_keep_as_is_until_one_choice_is_made() {
        let whole = RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![item(0, "whole.mp4", SessionStatus::Whole)],
            leftovers: 0,
        });
        let mut ui = shown(whole.clone());
        let offered = row(&ui, 0);
        assert_eq!(offered.action, Some(RowAction::Repair(Key::RecoveryRepair)));
        assert_eq!(offered.alternative, Some(RowAction::Keep));
        // Not for a recording that is not whole.
        assert!(!shown(scanned()).begin_keep(key(0)));
        assert!(ui.begin_keep(key(0)));
        let keeping = row(&ui, 0);
        assert_eq!(
            keeping.action,
            Some(RowAction::Working(Key::RecoveryKeeping))
        );
        assert_eq!(keeping.alternative, None);
        assert!(!keeping.enabled);
        assert!(!ui.begin_repair(key(0)));
        // Refused, then failed: the choice is open again.
        ui.finish(
            Err(RecoveryActionError::Busy),
            with_step(&whole, 0, RecoveryStep::Found),
        );
        assert_eq!(
            ui.refusal(Language::English).as_deref(),
            Some("Nothing was done: another recovery step is still running.")
        );
        let failed = RecoveryStep::KeepFailed {
            reason: "it does not read as complete any more".into(),
        };
        ui.finish(Ok(()), with_step(&whole, 0, failed));
        let row_failed = row(&ui, 0);
        assert_eq!(row_failed.tone, StatusTone::Danger);
        assert_eq!(
            row_failed.state,
            "Could not keep it as it is: it does not read as complete any more. Nothing was \
             changed."
        );
        assert_eq!(row_failed.alternative, Some(RowAction::Keep));
        // Kept: nothing left to do, and the notice says so.
        ui.finish(Ok(()), with_step(&whole, 0, RecoveryStep::Kept));
        let kept = row(&ui, 0);
        assert_eq!((kept.action, kept.alternative), (None, None));
        assert_eq!(kept.details, Vec::<String>::new());
        assert_eq!(
            ui.notice(Language::English).map(|notice| notice.text),
            Some("Recovery is done. The recordings are kept as they are.".into())
        );
    }

    /// The empty recording can be dismissed; the interrupted one has a
    /// shorter confirmed part when `confirmed` is set.
    fn offered(ui: &mut RecoveryUi, confirmed: bool) {
        use openrecord_application::ports::startup_recovery::ConfirmedPart;
        assert!(ui.set_choices(vec![
            RecordingChoices {
                key: key(0),
                dismiss: false,
                confirmed_part: confirmed.then_some(ConfirmedPart {
                    duration: Duration::from_secs(2),
                    fragments: 1,
                    unconfirmed_fragments: 1,
                }),
            },
            RecordingChoices {
                key: key(1),
                dismiss: true,
                confirmed_part: None,
            },
        ]));
    }

    const DISMISSAL: &str = "Dismiss \"empty.mp4\"? Nothing can be recovered from it. Nothing is \
                             deleted: it stays on disk as it is, and it is not listed again \
                             unless it changes.";

    #[test]
    fn an_unrecoverable_recording_is_dismissed_only_after_its_question() {
        let mut ui = shown(scanned());
        // Not offered until the port says it can be dismissed.
        assert_eq!(row(&ui, 1).action, None);
        assert!(!ui.ask_dismissal(key(1)));
        offered(&mut ui, false);
        assert!(!ui.set_choices(ui.choices.clone()), "the same choices");
        let empty = row(&ui, 1);
        assert_eq!(empty.action, Some(RowAction::Dismiss));
        assert_eq!(empty.tone, StatusTone::Neutral);
        assert_eq!((empty.alternative, empty.extra), (None, None));
        // Never a recording something can be recovered from.
        assert!(!ui.ask_dismissal(key(0)));
        assert_eq!(
            row(&ui, 0).action,
            Some(RowAction::Repair(Key::RecoveryRepair))
        );

        // Asked, then kept: nothing to confirm; Escape keeps too.
        ui.toggle();
        assert!(ui.ask_dismissal(key(1)));
        let asked = row(&ui, 1);
        assert_eq!(asked.question.as_deref(), Some(DISMISSAL));
        assert!(asked.dismissing);
        assert_eq!(ui.asked(), Some(key(1)));
        assert!(ui.keep());
        assert_eq!(ui.confirm_dismissal(), None);
        assert!(ui.ask_dismissal(key(1)));
        assert!(ui.escape());
        assert_eq!(ui.dismissing, None);
        assert!(ui.open);

        // Confirmed: it runs once, shows at once and blocks other steps.
        assert!(ui.ask_dismissal(key(1)));
        let dismissal = ui.confirm_dismissal().unwrap();
        assert_eq!(
            dismissal,
            ConfirmedDismissal {
                key: key(1),
                name: "empty.mp4".into(),
            }
        );
        assert_eq!(ui.confirm_dismissal(), None);
        let dismissing = row(&ui, 1);
        assert_eq!(
            dismissing.action,
            Some(RowAction::Working(Key::RecoveryDismissing))
        );
        assert_eq!(dismissing.question, None);
        assert!(ui.busy());
        assert!(!ui.begin_repair(key(0)));
        ui.finish(Ok(()), with_step(&scanned(), 1, RecoveryStep::Dismissed));
        let dismissed = row(&ui, 1);
        assert_eq!(
            dismissed.state,
            "Dismissed. It stays on disk as it is and is no longer listed."
        );
        assert_eq!(dismissed.action, None);
        assert_eq!(dismissed.details, Vec::<String>::new());
        assert!(!ui.ask_dismissal(key(1)));
        // The interrupted recording still needs attention.
        assert_eq!(
            ui.notice(Language::English).map(|notice| notice.text),
            Some("1 earlier recording needs attention.".into())
        );
    }

    #[test]
    fn a_failed_dismissal_says_why_and_can_be_asked_again() {
        let failed = RecoveryStep::DismissFailed {
            reason: "\"empty.mp4.ordismissed\" could not be read, written or removed (permission \
                     denied)"
                .into(),
        };
        let mut ui = shown(with_step(&scanned(), 1, failed));
        offered(&mut ui, false);
        let row = row(&ui, 1);
        assert_eq!(row.tone, StatusTone::Danger);
        assert!(row.state.starts_with("Could not dismiss it: "));
        assert!(row.state.ends_with(". It is still listed."));
        assert_eq!(row.action, Some(RowAction::Dismiss));
        assert!(ui.ask_dismissal(key(1)));
    }

    /// A recording open in another program may be whole: the report does not
    /// give it up, says what to do, and its question says the same.
    #[test]
    fn a_recording_that_could_not_be_read_is_not_said_to_be_lost() {
        let status = RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![item(1, "held.mp4", UNREAD)],
            leftovers: 0,
        });
        let mut ui = shown(status);
        offered(&mut ui, false);
        assert!(ui.ask_dismissal(key(1)));
        let english = row(&ui, 0);
        assert_eq!(english.tone, StatusTone::Warning);
        assert_eq!(
            english.state,
            "It could not be read, so what it holds is not known yet. Close the programs that \
             have it open, then check again."
        );
        let question = english.question.expect("asked");
        assert!(
            question.contains("may still hold a recording"),
            "{question}"
        );
        let french = ui.rows(Language::French).swap_remove(0);
        assert!(french.state.contains("vérifiez à nouveau"), "{french:?}");
        for said in [french.state, french.question.expect("asked")] {
            assert!(!said.contains("Rien ne peut"), "{said}");
        }
    }

    #[test]
    fn one_question_is_asked_at_a_time() {
        let mut ui = shown(with_step(&scanned(), 0, RecoveryStep::Repaired(full())));
        offered(&mut ui, false);
        assert!(ui.ask_removal(key(0)));
        assert!(ui.ask_dismissal(key(1)));
        assert_eq!(ui.confirming, None);
        assert_eq!(ui.confirm_removal(), None);
        assert_eq!(row(&ui, 0).question, None);
        assert!(ui.ask_removal(key(0)));
        assert_eq!(ui.dismissing, None);
        assert_eq!(ui.confirm_dismissal(), None);
        assert!(!row(&ui, 0).dismissing);
    }

    #[test]
    fn when_every_recording_left_is_dismissed_the_notice_says_so() {
        let only = RecoveryStatus::Scanned(RecoveryList {
            recordings: vec![RecoveryItem {
                step: RecoveryStep::Dismissed,
                ..item(
                    0,
                    "empty.mp4",
                    SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
                )
            }],
            leftovers: 0,
        });
        assert_eq!(
            shown(only)
                .notice(Language::English)
                .map(|notice| notice.text),
            Some("Recovery is done. Dismissed recordings are no longer listed.".into())
        );
    }

    #[test]
    fn the_confirmed_part_alone_is_offered_and_copied_when_it_is_shorter() {
        let mut ui = shown(scanned());
        assert_eq!(row(&ui, 0).extra, None);
        assert!(!ui.begin_repair_confirmed(key(0)));
        offered(&mut ui, true);
        let cut = row(&ui, 0);
        assert_eq!(cut.action, Some(RowAction::Repair(Key::RecoveryRepair)));
        assert_eq!(cut.extra, Some(RowAction::RepairConfirmed));
        assert!(!ui.begin_repair_confirmed(key(1)));
        assert!(ui.begin_repair_confirmed(key(0)));
        let repairing = row(&ui, 0);
        assert_eq!(
            repairing.state,
            "Copying the part confirmed as saved to disk to a new file and checking it…"
        );
        assert_eq!(repairing.extra, None);
        assert!(!ui.begin_repair_confirmed(key(0)));
        ui.finish(
            Ok(()),
            with_step(&scanned(), 0, RecoveryStep::Repaired(partial())),
        );
        assert_eq!(ui.confirmed_repair, None);
        let repaired = row(&ui, 0);
        assert_eq!(repaired.action, Some(RowAction::Remove));
        assert_eq!(repaired.extra, None);
        // A repair of everything says so while it runs.
        let mut ui = shown(scanned());
        offered(&mut ui, true);
        assert!(ui.begin_repair(key(0)));
        assert_eq!(
            row(&ui, 0).state,
            "Copying the complete part to a new file and checking it…"
        );
    }

    #[test]
    fn the_notice_the_rows_and_the_questions_speak_french() {
        let french = Language::French;
        let ui = shown(scanned());
        assert_eq!(
            ui.notice(french).map(|notice| notice.text).as_deref(),
            Some("2\u{a0}enregistrements précédents demandent votre attention.")
        );
        let rows = ui.rows(french);
        assert_eq!(
            rows[0].state,
            "Interrompu. Sa partie complète peut être copiée dans un nouveau fichier."
        );
        assert_eq!(rows[0].action, Some(RowAction::Repair(Key::RecoveryRepair)));
        assert!(rows[1]
            .state
            .starts_with("Rien ne peut être récupéré\u{a0}: "));
        let mut ui = shown(with_step(&scanned(), 0, RecoveryStep::Repaired(partial())));
        assert!(ui.ask_removal(key(0)));
        let question = ui.rows(french).swap_remove(0).question.unwrap_or_default();
        assert!(
            question.starts_with(
                "Supprimer l’original «\u{a0}cut.mp4\u{a0}»\u{a0}? Sa copie \
                 «\u{a0}cut.recovered.mp4\u{a0}» est partielle"
            ),
            "{question}"
        );
        assert!(question.contains("au moins "), "{question}");
        assert!(
            question.ends_with("Cette action est irréversible."),
            "{question}"
        );
        // A refusal keeps the port's words and is said in the language of
        // the moment it is read.
        ui.finish(Err(RecoveryActionError::InProgress), scanned());
        assert_eq!(
            ui.refusal(french).as_deref(),
            Some("Rien n’a été fait\u{a0}: il est en cours d’enregistrement.")
        );
        assert_eq!(
            ui.refusal(Language::English).as_deref(),
            Some("Nothing was done: it is being recorded.")
        );
    }
}
