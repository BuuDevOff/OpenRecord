//! The German texts of `english_backup.rs`.

use super::Key;

/// The keys of the settings backup with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::BackupTitle, "Sicherung der Einstellungen"),
    (
        Key::BackupIntro,
        "Der Export speichert Ihre Einstellungen in einer Datei, die Sie hier oder auf \
         einem anderen Computer importieren können. Import und Zurücksetzen wirken beim \
         nächsten Start von Open Record, und jede ersetzte Datei bleibt daneben als Kopie \
         erhalten.",
    ),
    (
        Key::BackupImportQuestion,
        "Diese Einstellungen importieren? Sie gelten ab dem nächsten Start von Open \
         Record.",
    ),
    (
        Key::BackupResetQuestion,
        "Alle Einstellungen beim nächsten Start von Open Record auf den Standard \
         zurücksetzen? Jede Einstellungsdatei bleibt daneben als Kopie erhalten, und die \
         Streamschlüssel Ihrer Ziele werden aus dem Anmeldespeicher gelöscht.",
    ),
    (
        Key::BackupExportFailed,
        "Export der Einstellungen nicht möglich. {why}",
    ),
    (
        Key::BackupImportFailed,
        "Import der Einstellungen nicht möglich. {why}",
    ),
    (
        Key::BackupResetFailed,
        "Zurücksetzen der Einstellungen nicht möglich. {why}",
    ),
    (
        Key::BackupCancelFailed,
        "Die Änderung für den nächsten Start ließ sich nicht abbrechen. {why}",
    ),
    (Key::BackupNoDialog, "Das Auswahlfenster ging nicht auf."),
    (Key::BackupListLast, "{first} und {last}"),
    (Key::BackupPreferences, "allgemeine Einstellungen"),
    (Key::BackupWorkspace, "Anordnung der Produktion"),
    (Key::BackupScenes, "Szenen"),
    (Key::BackupCollections, "Szenensammlungen"),
    (Key::BackupAudio, "Audio-Routing"),
    (Key::BackupDestinations, "Ziele"),
    (
        Key::BackupSecrets,
        "Streamschlüssel, Anmelde-Token und SRT-Passphrasen sind nie enthalten: Sie \
         bleiben im Anmeldespeicher dieses Computers. Auch Plugins und die von Ihnen \
         hinzugefügten Anmelderegistrierungen sind nicht enthalten. Die Adressen von \
         Browserquellen, Netzwerkstreams und Netzwerktönen sind so enthalten, wie sie \
         eingegeben wurden, samt privaten Token: Geben Sie die Datei mit Bedacht weiter.",
    ),
    (Key::BackupExported, "Exportierte Einstellungen: {files}."),
    (
        Key::BackupExportedNoKeys,
        "Die Ziele sind ohne ihre Streamschlüssel enthalten.",
    ),
    (
        Key::BackupLeftOut,
        "Ausgelassen, weil diese Version sie nicht lesen kann: {files}.",
    ),
    (
        Key::BackupReplaces,
        "Ersetzt: {files}; die jetzigen Dateien bleiben als Kopien erhalten.",
    ),
    (Key::BackupAdds, "Kommt hinzu: {files}."),
    (Key::BackupLeaves, "Unverändert: {files}."),
    (
        Key::BackupOneKeyless,
        "1 Ziel kommt ohne seinen Streamschlüssel: Auf dem Computer, von dem es exportiert \
         wurde, wird er wiedergefunden, sofern sich das Ziel seitdem nicht geändert hat; \
         anderswo fügen Sie ihn neu hinzu.",
    ),
    (
        Key::BackupManyKeyless,
        "{count} Ziele kommen ohne ihre Streamschlüssel: Auf dem Computer, von dem sie \
         exportiert wurden, werden die Schlüssel der seitdem unveränderten Ziele \
         wiedergefunden; anderswo fügen Sie jeden neu hinzu.",
    ),
    (
        Key::BackupOneKeyDeleted,
        "1 Ihrer Ziele ist in dieser Datei anders oder fehlt: Gespeicherter \
         Streamschlüssel und Anmeldung werden von diesem Computer gelöscht.",
    ),
    (
        Key::BackupManyKeysDeleted,
        "{count} Ihrer Ziele sind in dieser Datei anders oder fehlen: Gespeicherte \
         Streamschlüssel und Anmeldungen werden von diesem Computer gelöscht.",
    ),
    (
        Key::BackupImportWaiting,
        "Ein Import wartet: {files}. Er wirkt beim nächsten Start von Open Record.",
    ),
    (
        Key::BackupResetWaiting,
        "Das Zurücksetzen wartet: Beim nächsten Start von Open Record gelten wieder die \
         Standardwerte.",
    ),
    (
        Key::BackupCancelled,
        "Abgebrochen: Beim nächsten Start ändert sich nichts.",
    ),
    (Key::BackupImport, "Importieren"),
    (Key::BackupExporting, "Wird exportiert…"),
    (Key::BackupExport, "Einstellungen exportieren…"),
    (Key::BackupChecking, "Wird geprüft…"),
    (Key::BackupImportSettings, "Einstellungen importieren…"),
    (Key::BackupResetting, "Wird zurückgesetzt…"),
    (Key::BackupResetAsk, "Auf Standard zurücksetzen…"),
    (Key::BackupCancelImport, "Import abbrechen"),
    (Key::BackupCancelReset, "Zurücksetzen abbrechen"),
    (Key::BackupReset, "Zurücksetzen"),
    (Key::BackupCancel, "Abbrechen"),
    (
        Key::BackupWhyUnavailable,
        "In dieser Version gibt es keine Sicherung der Einstellungen.",
    ),
    (Key::BackupWhyUnreadable, "Die Datei war nicht lesbar."),
    (
        Key::BackupWhyNotArchive,
        "Diese Datei ist kein Einstellungsarchiv von Open Record.",
    ),
    (
        Key::BackupWhyTooLarge,
        "Diese Datei ist größer als {max}\u{a0}MiB und daher kein Einstellungsarchiv, das \
         diese Version lesen kann.",
    ),
    (
        Key::BackupWhyNewer,
        "Dieses Archiv stammt aus einem neueren Open Record (Format {found}; diese Version \
         liest Format {supported}). Aktualisieren Sie Open Record, um es zu importieren.",
    ),
    (
        Key::BackupWhyDamaged,
        "Dieses Einstellungsarchiv ist beschädigt.",
    ),
    (
        Key::BackupWhyEmpty,
        "Dieses Archiv enthält keine Einstellungen.",
    ),
    (
        Key::BackupWhyNewerFile,
        "Ein Teil dieses Archivs stammt aus einem neueren Open Record: {file}. \
         Aktualisieren Sie Open Record, um es zu importieren.",
    ),
    (
        Key::BackupWhyUnsupportedFile,
        "Ein Teil dieses Archivs hat ein Format, das diese Version nicht liest: {file}.",
    ),
    (
        Key::BackupWhyDamagedFile,
        "Ein Teil dieses Archivs ist beschädigt: {file}.",
    ),
    (
        Key::BackupWhyNothing,
        "Es gibt noch keine gespeicherten Einstellungen zum Exportieren.",
    ),
    (
        Key::BackupWhySettings,
        "Der Einstellungsordner war nicht lesbar.",
    ),
    (
        Key::BackupWhyInside,
        "Wählen Sie für das Archiv einen Ordner außerhalb des Einstellungsordners.",
    ),
    (
        Key::BackupWhyUnwritable,
        "Die Datei konnte nicht geschrieben werden.",
    ),
];
