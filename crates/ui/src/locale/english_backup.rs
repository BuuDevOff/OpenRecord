//! The English table of the settings backup (ADR-0294).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::BackupPreferences,
    Key::BackupWorkspace,
    Key::BackupScenes,
    Key::BackupCollections,
    Key::BackupAudio,
    Key::BackupDestinations,
];

/// The keys of the settings backup with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::BackupTitle, "Settings backup"),
    (
        Key::BackupIntro,
        "Export saves your settings in one file that you can import here or on another \
         computer. Import and reset take effect the next time Open Record starts, and each \
         file they replace is kept beside it as a copy.",
    ),
    (
        Key::BackupImportQuestion,
        "Import these settings? They take effect the next time Open Record starts.",
    ),
    (
        Key::BackupResetQuestion,
        "Reset every setting to its default the next time Open Record starts? Each settings \
         file is kept beside it as a copy, and the stream keys of your destinations are \
         deleted from the credential store.",
    ),
    (
        Key::BackupExportFailed,
        "Could not export the settings. {why}",
    ),
    (
        Key::BackupImportFailed,
        "Could not import the settings. {why}",
    ),
    (
        Key::BackupResetFailed,
        "Could not reset the settings. {why}",
    ),
    (
        Key::BackupCancelFailed,
        "Could not cancel the change waiting for the next start. {why}",
    ),
    (Key::BackupNoDialog, "The file dialog did not open."),
    (Key::BackupListLast, "{first} and {last}"),
    (Key::BackupPreferences, "preferences"),
    (Key::BackupWorkspace, "production layout"),
    (Key::BackupScenes, "scenes"),
    (Key::BackupCollections, "scene collections"),
    (Key::BackupAudio, "audio routing"),
    (Key::BackupDestinations, "destinations"),
    (
        Key::BackupSecrets,
        "Stream keys, sign-in tokens and SRT passphrases are never included: they stay in this \
         computer's credential store. Plugins and the sign-in registrations you added are not \
         included either. The addresses of browser sources, network streams and \
         network sounds are included as they were typed, with any private token in them: share \
         the file with care.",
    ),
    (Key::BackupExported, "Settings exported: {files}."),
    (
        Key::BackupExportedNoKeys,
        "The destinations are in it without their stream keys.",
    ),
    (
        Key::BackupLeftOut,
        "Left out because this build cannot read them: {files}.",
    ),
    (
        Key::BackupReplaces,
        "Replaces your {files}; the current files are kept as copies.",
    ),
    (Key::BackupAdds, "Adds {files}."),
    (Key::BackupLeaves, "Leaves your {files} as they are."),
    (
        Key::BackupOneKeyless,
        "1 destination comes without its stream key: on the computer it was exported from the \
         key is found again unless the destination changed since; elsewhere, add it again.",
    ),
    (
        Key::BackupManyKeyless,
        "{count} destinations come without their stream keys: on the computer they were \
         exported from the keys of those that did not change since are found again; elsewhere, \
         add each key again.",
    ),
    (
        Key::BackupOneKeyDeleted,
        "1 of your destinations is different or missing in this file: its saved stream key and \
         sign-in are deleted from this computer.",
    ),
    (
        Key::BackupManyKeysDeleted,
        "{count} of your destinations are different or missing in this file: their saved \
         stream keys and sign-ins are deleted from this computer.",
    ),
    (
        Key::BackupImportWaiting,
        "An import of your {files} is waiting: it takes effect the next time Open Record starts.",
    ),
    (
        Key::BackupResetWaiting,
        "A reset is waiting: the settings go back to their defaults the next time Open Record \
         starts.",
    ),
    (
        Key::BackupCancelled,
        "Cancelled: nothing changes at the next start.",
    ),
    (Key::BackupImport, "Import"),
    (Key::BackupExporting, "Exporting…"),
    (Key::BackupExport, "Export settings…"),
    (Key::BackupChecking, "Checking…"),
    (Key::BackupImportSettings, "Import settings…"),
    (Key::BackupResetting, "Resetting…"),
    (Key::BackupResetAsk, "Reset to defaults…"),
    (Key::BackupCancelImport, "Cancel the import"),
    (Key::BackupCancelReset, "Cancel the reset"),
    (Key::BackupReset, "Reset"),
    (Key::BackupCancel, "Cancel"),
    // Why the archive was refused (SettingsArchiveError).
    (
        Key::BackupWhyUnavailable,
        "Settings backup is not available in this build.",
    ),
    (Key::BackupWhyUnreadable, "The file could not be read."),
    (
        Key::BackupWhyNotArchive,
        "This file is not an Open Record settings archive.",
    ),
    (
        Key::BackupWhyTooLarge,
        "This file is larger than {max} MiB, so it is not a settings archive this build can read.",
    ),
    (
        Key::BackupWhyNewer,
        "This archive was made by a newer Open Record (format {found}; this build reads format \
         {supported}). Update Open Record to import it.",
    ),
    (Key::BackupWhyDamaged, "This settings archive is damaged."),
    (Key::BackupWhyEmpty, "This archive holds no settings."),
    (
        Key::BackupWhyNewerFile,
        "Part of this archive was saved by a newer Open Record: {file}. Update Open Record to \
         import it.",
    ),
    (
        Key::BackupWhyUnsupportedFile,
        "Part of this archive is in a format this build does not read: {file}.",
    ),
    (
        Key::BackupWhyDamagedFile,
        "Part of this archive is damaged: {file}.",
    ),
    (
        Key::BackupWhyNothing,
        "There are no saved settings to export yet.",
    ),
    (
        Key::BackupWhySettings,
        "The settings folder could not be read.",
    ),
    (
        Key::BackupWhyInside,
        "Choose a folder outside the settings folder for the archive.",
    ),
    (Key::BackupWhyUnwritable, "The file could not be written."),
];
