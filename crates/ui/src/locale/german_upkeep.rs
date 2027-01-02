//! The German texts of `english_upkeep.rs`.

use super::Key;

/// The keys of these sections with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Ordner für reparierte Kopien"),
    (
        Key::CopiesHelp,
        "Reparaturen schreiben ihre Kopie dorthin. Das Original wird nie geändert.",
    ),
    (Key::CopiesReading, "Ordner wird gelesen."),
    (Key::CopiesBeside, "Kopien kommen neben ihre Aufnahme."),
    (
        Key::CopiesGone,
        "Ordner nicht erreichbar: Kopien kommen neben ihre Aufnahme.",
    ),
    (Key::CopiesChoose, "Ordner wählen"),
    (Key::CopiesReset, "Neben jede Aufnahme"),
    (
        Key::CopiesNotSaved,
        "Die Wahl konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::CopiesNotRead,
        "Der Ordner konnte nicht gelesen werden: {reason}.",
    ),
    (
        Key::CopiesUnavailable,
        "In dieser Version lässt sich kein Ordner für reparierte Kopien wählen.",
    ),
    (Key::ReserveSection, "Notreserve"),
    (Key::ReserveLabel, "Größe in MiB"),
    (
        Key::ReserveHelp,
        "Von {min} bis {max}. Bleibt bei der Aufnahme frei, damit auch ein voller \
         Datenträger Platz lässt, die Datei abzuschließen.",
    ),
    (
        Key::ReserveSaved,
        "Gespeichert. Gilt ab der nächsten Aufnahme.",
    ),
    (
        Key::ReserveNotSaved,
        "Die Größe konnte nicht gespeichert werden: {reason}.",
    ),
    (Key::NumberWhole, "Geben Sie eine ganze Zahl ein."),
    (
        Key::NumberBounds,
        "Wählen Sie eine Zahl von {min} bis {max}.",
    ),
    (Key::CrashSection, "Absturzprotokolle"),
    (
        Key::CrashHelp,
        "Bleiben auf diesem Computer. Sie können sie lesen oder löschen.",
    ),
    (Key::CrashNone, "Es gibt keine Absturzprotokolle."),
    (
        Key::CrashCount,
        "Gespeicherte Absturzprotokolle: {count} ({size}).",
    ),
    (Key::CrashOpen, "Ordner öffnen"),
    (Key::CrashDelete, "Löschen…"),
    (
        Key::CrashQuestion,
        "Alle Absturzprotokolle löschen? Sie lassen sich nicht wiederherstellen.",
    ),
    (Key::CrashConfirm, "Protokolle löschen"),
    (Key::CrashDeleted, "Gelöschte Absturzprotokolle: {count}."),
    (Key::KeepSection, "Wie lange Dateien bleiben"),
    (
        Key::KeepWhat,
        "Entfernt alte Absturzprotokolle und Installationsdateien von Updates. Ihre \
         Aufnahmen, Clips und Einstellungen bleiben.",
    ),
    (
        Key::KeepOff,
        "Aus: Nichts wird wegen seines Alters entfernt.",
    ),
    (
        Key::KeepOn,
        "Ein: Beim Schließen von Open Record wird entfernt, was älter als {days} \
         {days:Tag|Tage} ist.",
    ),
    (Key::KeepLabel, "Tage bis zum Löschen"),
    (Key::KeepHelp, "Von {min} bis {max}."),
    (Key::KeepTurnOn, "Einschalten…"),
    (Key::KeepChange, "Ändern…"),
    (Key::KeepTurnOff, "Ausschalten"),
    (
        Key::KeepQuestion,
        "Dateien entfernen, die älter sind als so viele Tage, jetzt und bei jedem \
         Schließen von Open Record: {days}?",
    ),
    (
        Key::KeepCrashNow,
        "Jetzt entfernte Absturzprotokolle: {count} ({size}).",
    ),
    (
        Key::KeepInstallersNow,
        "Jetzt entfernte Installationsdateien von Updates: {count} ({size}).",
    ),
    (Key::KeepNever, "Aufnahmen werden nie entfernt."),
    (Key::KeepConfirm, "Alte Dateien entfernen"),
    (Key::KeepSaved, "Gespeichert. Entfernte Dateien: {count}."),
    (
        Key::KeepStopped,
        "Ausgeschaltet. Dateien bleiben, bis Sie sie löschen.",
    ),
    (Key::OwnFilesCancel, "Abbrechen"),
    (
        Key::OwnFilesNotRead,
        "Die Dateien konnten nicht gelesen werden: {reason}.",
    ),
    (
        Key::OwnFilesNotDeleted,
        "Dateien, die sich nicht löschen ließen, vielleicht weil ein anderes Programm sie \
         geöffnet hat: {count}.",
    ),
    (
        Key::OwnFilesNotSaved,
        "Die Wahl konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::RecoveryCopyChosen,
        "Sie liegt im Ordner für reparierte Kopien.",
    ),
    (
        Key::RecoveryCopyMissing,
        "Der Ordner für reparierte Kopien wurde nicht gefunden, daher liegt sie neben der \
         Aufnahme.",
    ),
    (
        Key::RecoveryCopyFull,
        "Der Ordner für reparierte Kopien hat zu wenig Platz, daher liegt sie neben der \
         Aufnahme.",
    ),
    (
        Key::RecoveryCopyUnusable,
        "Der Ordner für reparierte Kopien war nicht beschreibbar, daher liegt sie neben \
         der Aufnahme.",
    ),
    (
        Key::SearchWordsCopies,
        "Reparatur, Kopie, gerettet, Speicherort",
    ),
    (
        Key::SearchWordsReserve,
        "Datenträger voll, Platz, Sicherheit",
    ),
    (
        Key::SearchWordsCrash,
        "Absturzberichte, Protokolldateien, Bugs, Logs",
    ),
    (
        Key::SearchWordsKeep,
        "Aufbewahrung, aufräumen, alte Dateien, Tage",
    ),
];
