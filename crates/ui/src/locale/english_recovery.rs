//! The English table of the recovery notice and report: what the scan
//! of earlier recordings found and what each step says (ADR-0207).

use super::Key;

/// The keys of the recovery report that are clauses joined into a
/// sentence by the code that says them, so they start with a small
/// letter in every language.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[Key::RecoveryCutEnd, Key::RecoveryAtLeastEnd];

/// The keys of the recovery notice and report with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The notice.
    (Key::RecoveryRefused, "Nothing was done: {error}."),
    (
        Key::RecoveryScanFailed,
        "Could not check earlier recordings: {reason}.",
    ),
    (
        Key::RecoveryDoneCopies,
        "Recovery is done. The repaired copies are kept.",
    ),
    (
        Key::RecoveryDoneKept,
        "Recovery is done. The recordings are kept as they are.",
    ),
    (
        Key::RecoveryDoneDismissed,
        "Recovery is done. Dismissed recordings are no longer listed.",
    ),
    (
        Key::RecoveryNeedsOne,
        "{count} earlier recording needs attention.",
    ),
    (
        Key::RecoveryNeedsMany,
        "{count} earlier recordings need attention.",
    ),
    (Key::RecoveryReview, "Review"),
    (Key::RecoveryReviewName, "Review earlier recordings"),
    (Key::RecoveryChecking, "Checking…"),
    (Key::RecoveryCheckAgain, "Check again"),
    (Key::RecoveryRescanName, "Check the recordings folder again"),
    (Key::RecoveryHide, "Hide"),
    (Key::RecoveryHideName, "Hide until Open Record starts again"),
    // The report.
    (Key::RecoveryTitle, "Earlier recordings"),
    (Key::RecoveryNothingLeft, "Nothing left to do"),
    (Key::RecoveryToReview, "{count} to review"),
    (
        Key::RecoveryExplain,
        "A repair writes a new copy, next to the recording or in the folder \
         chosen in Settings, and checks it. The original stays \
         until you remove it. A complete recording can also be kept as it is, and one nothing \
         can be recovered from can be dismissed: it stays on disk, unlisted.",
    ),
    (
        Key::RecoveryOneStep,
        "One step at a time: the other buttons wait for this one to finish.",
    ),
    // A recording's state.
    (
        Key::RecoveryFoundWhole,
        "Complete, but it was not stopped cleanly.",
    ),
    (
        Key::RecoveryFoundRecoverable,
        "Interrupted. Its complete part can be copied to a new file.",
    ),
    (
        Key::RecoveryFoundUnrecoverable,
        "Nothing can be recovered: {reason}.",
    ),
    (
        Key::RecoveryFoundUnreadable,
        "It could not be read, so what it holds is not known yet. Close the programs that have \
         it open, then check again.",
    ),
    (
        Key::RecoveryFoundNewer,
        "Recorded by a newer version of Open Record, so it is left alone.",
    ),
    (
        Key::RecoveryRepairingConfirmed,
        "Copying the part confirmed as saved to disk to a new file and checking it…",
    ),
    (
        Key::RecoveryRepairingComplete,
        "Copying the complete part to a new file and checking it…",
    ),
    (
        Key::RecoveryRepairFailed,
        "Could not repair it: {reason}. The original is kept.",
    ),
    (Key::RecoveryRemovingOriginal, "Removing the original…"),
    (
        Key::RecoveryRemoveFailed,
        "Could not remove the original: {reason}. Its copy \"{copy}\" is kept.",
    ),
    (
        Key::RecoveryRemoved,
        "The original was removed. Its copy \"{copy}\" is kept.",
    ),
    (
        Key::RecoveryKeepingCheck,
        "Checking that it is complete, then keeping it as it is…",
    ),
    (
        Key::RecoveryKeepFailed,
        "Could not keep it as it is: {reason}. Nothing was changed.",
    ),
    (
        Key::RecoveryKept,
        "Kept as it is. It is a finished recording now.",
    ),
    (Key::RecoveryDismissingNote, "Noting that it is dismissed…"),
    (
        Key::RecoveryDismissFailed,
        "Could not dismiss it: {reason}. It is still listed.",
    ),
    (
        Key::RecoveryDismissed,
        "Dismissed. It stays on disk as it is and is no longer listed.",
    ),
    (
        Key::RecoveryRepairedWhole,
        "Repaired. Its copy \"{copy}\" holds all of it: {kept}.",
    ),
    (
        Key::RecoveryRepairedPartial,
        "Repaired. Its copy \"{copy}\" is partial, shorter than the recording: it keeps \
         {kept}, and {missing} is missing.",
    ),
    (Key::RecoveryCutEnd, "the cut end"),
    (Key::RecoveryAtLeastEnd, "at least {duration} at the end"),
    // A recording's buttons.
    (Key::RecoveryRepair, "Repair to a copy"),
    (Key::RecoveryTryAgain, "Try again"),
    (Key::RecoveryRepairing, "Repairing…"),
    (Key::RecoveryRemoving, "Removing…"),
    (Key::RecoveryKeeping, "Keeping…"),
    (Key::RecoveryDismissing, "Dismissing…"),
    (Key::RecoveryActionName, "{action}: {name}"),
    (Key::RecoveryRemoveOriginalAsk, "Remove the original…"),
    (
        Key::RecoveryRemoveOriginalName,
        "Remove the original {name}",
    ),
    (Key::RecoveryKeepAsIs, "Keep as is"),
    (Key::RecoveryKeepAsIsName, "Keep {name} as it is"),
    (Key::RecoveryCopyConfirmed, "Copy the confirmed part"),
    (
        Key::RecoveryCopyConfirmedName,
        "Copy only the part of {name} confirmed as saved to disk",
    ),
    (Key::RecoveryDismissAsk, "Dismiss…"),
    (Key::RecoveryDismissName, "Dismiss {name}"),
    // The questions.
    (
        Key::RecoveryRemoveQuestionWhole,
        "Remove the original \"{name}\"? Its copy \"{copy}\" holds all of it. This cannot be \
         undone.",
    ),
    (
        Key::RecoveryRemoveQuestionPartial,
        "Remove the original \"{name}\"? Its copy \"{copy}\" is partial, shorter than the \
         recording: it keeps {kept}, and {missing} is lost with the original. This cannot be \
         undone.",
    ),
    (
        Key::RecoveryDismissQuestion,
        "Dismiss \"{name}\"? Nothing can be recovered from it. Nothing is deleted: it stays on \
         disk as it is, and it is not listed again unless it changes.",
    ),
    (
        Key::RecoveryDismissUnreadQuestion,
        "Dismiss \"{name}\"? It could not be read, so it may still hold a recording. Nothing is \
         deleted: it stays on disk as it is, and it is listed again once it can be read.",
    ),
    (Key::RecoveryKeep, "Keep"),
    (Key::RecoveryKeepListed, "Keep listed"),
    (Key::RecoveryRemoveOriginal, "Remove original"),
    (Key::RecoveryDismiss, "Dismiss"),
];
