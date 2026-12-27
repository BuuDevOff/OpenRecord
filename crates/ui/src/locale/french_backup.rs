//! The French table of the settings backup (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::BackupDestinations];

/// The keys of the settings backup with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::BackupTitle, "Sauvegarde des paramètres"),
    (
        Key::BackupIntro,
        "L’export enregistre vos paramètres dans un seul fichier que vous pouvez importer ici \
         ou sur un autre ordinateur. L’import et la réinitialisation prennent effet au \
         prochain démarrage d’Open Record, et chaque fichier remplacé est gardé en copie à \
         côté.",
    ),
    (
        Key::BackupImportQuestion,
        "Importer ces paramètres\u{a0}? Ils prennent effet au prochain démarrage d’Open Record.",
    ),
    (
        Key::BackupResetQuestion,
        "Réinitialiser tous les paramètres au prochain démarrage d’Open Record\u{a0}? Chaque \
         fichier de paramètres est gardé en copie à côté, et les clés de stream de vos \
         destinations sont supprimées du coffre d’identifiants.",
    ),
    (
        Key::BackupExportFailed,
        "Impossible d’exporter les paramètres. {why}",
    ),
    (
        Key::BackupImportFailed,
        "Impossible d’importer les paramètres. {why}",
    ),
    (
        Key::BackupResetFailed,
        "Impossible de réinitialiser les paramètres. {why}",
    ),
    (
        Key::BackupCancelFailed,
        "Impossible d’annuler la modification en attente du prochain démarrage. {why}",
    ),
    (
        Key::BackupNoDialog,
        "La boîte de dialogue des fichiers ne s’est pas ouverte.",
    ),
    (Key::BackupListLast, "{first} et {last}"),
    (Key::BackupPreferences, "préférences"),
    (Key::BackupWorkspace, "disposition de Production"),
    (Key::BackupScenes, "scènes"),
    (Key::BackupCollections, "collections de scènes"),
    (Key::BackupAudio, "routage audio"),
    (Key::BackupDestinations, "destinations"),
    (
        Key::BackupSecrets,
        "Les clés de stream, les jetons de connexion et les phrases secrètes SRT ne sont \
         jamais inclus\u{a0}: ils restent dans le coffre d’identifiants de cet ordinateur. \
         Les plugins et les inscriptions de connexion que vous avez ajoutées n’y sont pas non \
         plus. \
         Les adresses des sources navigateur, des flux réseau et des sons du réseau sont \
         incluses telles qu’elles ont été saisies, avec les jetons privés qu’elles \
         contiennent\u{a0}: partagez le fichier avec prudence.",
    ),
    (Key::BackupExported, "Paramètres exportés\u{a0}: {files}."),
    (
        Key::BackupExportedNoKeys,
        "Les destinations y sont sans leurs clés de stream.",
    ),
    (
        Key::BackupLeftOut,
        "Laissés de côté car cette version ne peut pas les lire\u{a0}: {files}.",
    ),
    (
        Key::BackupReplaces,
        "Remplacés\u{a0}: {files}\u{a0}; les fichiers actuels sont gardés en copie.",
    ),
    (Key::BackupAdds, "Ajoutés\u{a0}: {files}."),
    (Key::BackupLeaves, "Inchangés\u{a0}: {files}."),
    (
        Key::BackupOneKeyless,
        "1\u{a0}destination arrive sans sa clé de stream\u{a0}: sur l’ordinateur d’où elle a \
         été exportée, la clé est retrouvée sauf si la destination a changé depuis\u{a0}; \
         ailleurs, ajoutez-la de nouveau.",
    ),
    (
        Key::BackupManyKeyless,
        "{count}\u{a0}destinations arrivent sans leurs clés de stream\u{a0}: sur l’ordinateur \
         d’où elles ont été exportées, les clés de celles qui n’ont pas changé depuis sont \
         retrouvées\u{a0}; ailleurs, ajoutez chaque clé de nouveau.",
    ),
    (
        Key::BackupOneKeyDeleted,
        "1 de vos destinations est différente ou absente de ce fichier\u{a0}: sa clé de stream \
         et sa connexion enregistrées sont supprimées de cet ordinateur.",
    ),
    (
        Key::BackupManyKeysDeleted,
        "{count} de vos destinations sont différentes ou absentes de ce fichier\u{a0}: leurs \
         clés de stream et leurs connexions enregistrées sont supprimées de cet ordinateur.",
    ),
    (
        Key::BackupImportWaiting,
        "Un import est en attente ({files})\u{a0}: il prend effet au prochain démarrage d’Open \
         Record.",
    ),
    (
        Key::BackupResetWaiting,
        "Une réinitialisation est en attente\u{a0}: les paramètres reviennent à leurs valeurs \
         par défaut au prochain démarrage d’Open Record.",
    ),
    (
        Key::BackupCancelled,
        "Annulé\u{a0}: rien ne change au prochain démarrage.",
    ),
    (Key::BackupImport, "Importer"),
    (Key::BackupExporting, "Export en cours…"),
    (Key::BackupExport, "Exporter les paramètres…"),
    (Key::BackupChecking, "Vérification…"),
    (Key::BackupImportSettings, "Importer des paramètres…"),
    (Key::BackupResetting, "Réinitialisation…"),
    (Key::BackupResetAsk, "Rétablir les valeurs par défaut…"),
    (Key::BackupCancelImport, "Annuler l’import"),
    (Key::BackupCancelReset, "Annuler la réinitialisation"),
    (Key::BackupReset, "Réinitialiser"),
    (Key::BackupCancel, "Annuler"),
    // Why the archive was refused (SettingsArchiveError).
    (
        Key::BackupWhyUnavailable,
        "La sauvegarde des paramètres n’est pas disponible dans cette version.",
    ),
    (Key::BackupWhyUnreadable, "Le fichier n’a pas pu être lu."),
    (
        Key::BackupWhyNotArchive,
        "Ce fichier n’est pas une archive de paramètres d’Open Record.",
    ),
    (
        Key::BackupWhyTooLarge,
        "Ce fichier dépasse {max}\u{a0}Mio\u{a0}: ce n’est pas une archive de paramètres que \
         cette version peut lire.",
    ),
    (
        Key::BackupWhyNewer,
        "Cette archive vient d’une version plus récente d’Open Record (format {found}\u{a0}; \
         cette version lit le format {supported}). Mettez Open Record à jour pour l’importer.",
    ),
    (
        Key::BackupWhyDamaged,
        "Cette archive de paramètres est endommagée.",
    ),
    (
        Key::BackupWhyEmpty,
        "Cette archive ne contient aucun paramètre.",
    ),
    (
        Key::BackupWhyNewerFile,
        "Une partie de cette archive vient d’une version plus récente d’Open Record\u{a0}: \
         {file}. Mettez Open Record à jour pour l’importer.",
    ),
    (
        Key::BackupWhyUnsupportedFile,
        "Une partie de cette archive est dans un format que cette version ne lit pas\u{a0}: \
         {file}.",
    ),
    (
        Key::BackupWhyDamagedFile,
        "Une partie de cette archive est endommagée\u{a0}: {file}.",
    ),
    (
        Key::BackupWhyNothing,
        "Il n’y a pas encore de paramètres enregistrés à exporter.",
    ),
    (
        Key::BackupWhySettings,
        "Le dossier de paramètres n’a pas pu être lu.",
    ),
    (
        Key::BackupWhyInside,
        "Choisissez pour l’archive un dossier hors du dossier de paramètres.",
    ),
    (
        Key::BackupWhyUnwritable,
        "Le fichier n’a pas pu être écrit.",
    ),
];
