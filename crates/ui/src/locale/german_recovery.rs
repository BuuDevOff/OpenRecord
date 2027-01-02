//! The German texts of `english_recovery.rs`.

use super::Key;

/// The keys of the recovery notice and report with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::RecoveryRefused, "Es wurde nichts getan: {error}."),
    (
        Key::RecoveryScanFailed,
        "Frühere Aufnahmen konnten nicht geprüft werden: {reason}.",
    ),
    (
        Key::RecoveryDoneCopies,
        "Die Rettung ist fertig. Die reparierten Kopien bleiben erhalten.",
    ),
    (
        Key::RecoveryDoneKept,
        "Die Rettung ist fertig. Die Aufnahmen bleiben, wie sie sind.",
    ),
    (
        Key::RecoveryDoneDismissed,
        "Die Rettung ist fertig. Aussortierte Aufnahmen werden nicht mehr aufgelistet.",
    ),
    (
        Key::RecoveryNeedsOne,
        "{count}\u{a0}frühere Aufnahme braucht Aufmerksamkeit.",
    ),
    (
        Key::RecoveryNeedsMany,
        "{count}\u{a0}frühere Aufnahmen brauchen Aufmerksamkeit.",
    ),
    (Key::RecoveryReview, "Ansehen"),
    (Key::RecoveryReviewName, "Frühere Aufnahmen ansehen"),
    (Key::RecoveryChecking, "Wird geprüft…"),
    (Key::RecoveryCheckAgain, "Erneut prüfen"),
    (Key::RecoveryRescanName, "Aufnahmeordner erneut prüfen"),
    (Key::RecoveryHide, "Ausblenden"),
    (
        Key::RecoveryHideName,
        "Bis zum nächsten Start von Open Record ausblenden",
    ),
    (Key::RecoveryTitle, "Frühere Aufnahmen"),
    (Key::RecoveryNothingLeft, "Nichts mehr zu tun"),
    (Key::RecoveryToReview, "{count} zu prüfen"),
    (
        Key::RecoveryExplain,
        "Eine Reparatur schreibt eine neue Kopie neben die Aufnahme oder in den unter \
         „Einstellungen“ gewählten Ordner und prüft sie. Das Original bleibt, bis Sie es \
         entfernen. Eine vollständige Aufnahme lässt sich auch behalten, wie sie ist. \
         Eine, aus der nichts zu retten ist, lässt sich aussortieren: Sie bleibt auf dem \
         Datenträger, aber nicht in der Liste.",
    ),
    (
        Key::RecoveryOneStep,
        "Immer nur ein Schritt: Die anderen Schaltflächen warten, bis dieser fertig ist.",
    ),
    (
        Key::RecoveryFoundWhole,
        "Vollständig, aber nicht sauber beendet.",
    ),
    (
        Key::RecoveryFoundRecoverable,
        "Unterbrochen. Der vollständige Teil lässt sich in eine neue Datei kopieren.",
    ),
    (
        Key::RecoveryFoundUnrecoverable,
        "Es lässt sich nichts retten: {reason}.",
    ),
    (
        Key::RecoveryFoundUnreadable,
        "Die Aufnahme war nicht lesbar, ihr Inhalt ist daher noch unbekannt. Schließen Sie \
         die Programme, die sie geöffnet haben, und prüfen Sie dann erneut.",
    ),
    (
        Key::RecoveryFoundNewer,
        "Mit einer neueren Version von Open Record aufgenommen und daher nicht angerührt.",
    ),
    (
        Key::RecoveryRepairingConfirmed,
        "Der sicher gespeicherte Teil wird in eine neue Datei kopiert und geprüft…",
    ),
    (
        Key::RecoveryRepairingComplete,
        "Der vollständige Teil wird in eine neue Datei kopiert und geprüft…",
    ),
    (
        Key::RecoveryRepairFailed,
        "Reparieren war nicht möglich: {reason}. Das Original bleibt erhalten.",
    ),
    (Key::RecoveryRemovingOriginal, "Das Original wird entfernt…"),
    (
        Key::RecoveryRemoveFailed,
        "Das Original konnte nicht entfernt werden: {reason}. Die Kopie „{copy}“ bleibt \
         erhalten.",
    ),
    (
        Key::RecoveryRemoved,
        "Das Original wurde entfernt. Die Kopie „{copy}“ bleibt erhalten.",
    ),
    (
        Key::RecoveryKeepingCheck,
        "Die Aufnahme wird geprüft und dann unverändert behalten…",
    ),
    (
        Key::RecoveryKeepFailed,
        "Unverändert behalten war nicht möglich: {reason}. Es wurde nichts geändert.",
    ),
    (
        Key::RecoveryKept,
        "Unverändert behalten. Es ist jetzt eine fertige Aufnahme.",
    ),
    (
        Key::RecoveryDismissingNote,
        "Wird als aussortiert vermerkt…",
    ),
    (
        Key::RecoveryDismissFailed,
        "Aussortieren nicht möglich: {reason}. Sie steht weiter in der Liste.",
    ),
    (
        Key::RecoveryDismissed,
        "Aussortiert. Sie bleibt unverändert auf dem Datenträger, aber nicht mehr in der \
         Liste.",
    ),
    (
        Key::RecoveryRepairedWhole,
        "Repariert. Die Kopie „{copy}“ enthält alles: {kept}.",
    ),
    (
        Key::RecoveryRepairedPartial,
        "Repariert. Die Kopie „{copy}“ ist unvollständig und kürzer als die Aufnahme: Sie \
         enthält {kept}, und {missing} fehlt.",
    ),
    (Key::RecoveryCutEnd, "das gekappte Ende"),
    (Key::RecoveryAtLeastEnd, "mindestens {duration} am Ende"),
    (Key::RecoveryRepair, "In Kopie reparieren"),
    (Key::RecoveryTryAgain, "Wiederholen"),
    (Key::RecoveryRepairing, "Wird repariert…"),
    (Key::RecoveryRemoving, "Wird entfernt…"),
    (Key::RecoveryKeeping, "Wird behalten…"),
    (Key::RecoveryDismissing, "Wird aussortiert…"),
    (Key::RecoveryActionName, "{action}: {name}"),
    (Key::RecoveryRemoveOriginalAsk, "Original entfernen…"),
    (Key::RecoveryRemoveOriginalName, "Original {name} entfernen"),
    (Key::RecoveryKeepAsIs, "Unverändert behalten"),
    (Key::RecoveryKeepAsIsName, "{name} unverändert behalten"),
    (Key::RecoveryCopyConfirmed, "Sicheren Teil kopieren"),
    (
        Key::RecoveryCopyConfirmedName,
        "Nur den sicher gespeicherten Teil von {name} kopieren",
    ),
    (Key::RecoveryDismissAsk, "Aussortieren…"),
    (Key::RecoveryDismissName, "{name} aussortieren"),
    (
        Key::RecoveryRemoveQuestionWhole,
        "Original „{name}“ entfernen? Die Kopie „{copy}“ enthält alles. Das lässt sich \
         nicht rückgängig machen.",
    ),
    (
        Key::RecoveryRemoveQuestionPartial,
        "Original „{name}“ entfernen? Die Kopie „{copy}“ ist unvollständig und kürzer als \
         die Aufnahme: Sie enthält {kept}, und {missing} geht mit dem Original verloren. \
         Das lässt sich nicht rückgängig machen.",
    ),
    (
        Key::RecoveryDismissQuestion,
        "„{name}“ aussortieren? Daraus lässt sich nichts retten. Es wird nichts gelöscht: \
         Die Datei bleibt, wie sie ist, und wird nur wieder aufgelistet, wenn sie sich \
         ändert.",
    ),
    (
        Key::RecoveryDismissUnreadQuestion,
        "„{name}“ aussortieren? Die Datei war nicht lesbar und kann noch eine Aufnahme \
         enthalten. Es wird nichts gelöscht: Sie bleibt unverändert auf dem Datenträger \
         und erscheint wieder in der Liste, sobald sie lesbar ist.",
    ),
    (Key::RecoveryKeep, "Behalten"),
    (Key::RecoveryKeepListed, "In der Liste lassen"),
    (Key::RecoveryRemoveOriginal, "Original entfernen"),
    (Key::RecoveryDismiss, "Aussortieren"),
];
