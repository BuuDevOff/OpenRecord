//! The French table of the Instant Delay page of Settings (ADR-0225).
//! Same rules as `french.rs`.

use super::Key;

/// The keys of the Instant Delay page with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Délai instantané"),
    (
        Key::CategoryInstantDelaySummary,
        "Le délai de diffusion, vos préréglages et la confirmation avant une baisse.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Délai de diffusion, retard, différé, sniping, latence, protection",
    ),
    (
        Key::DelayNotRunning,
        "Ces réglages sont gardés pour le délai instantané\u{a0}; cette version ne retarde pas encore la diffusion.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "Le délai enregistré ici s’applique dès le prochain passage en direct, à toutes les chaînes, et ne change pas pendant la diffusion.",
    ),
    (Key::DelayReading, "Lecture du délai enregistré…"),
    // The delay.
    (Key::DelaySection, "Délai"),
    (Key::DelayUnitTitle, "Afficher les délais en"),
    (Key::DelayUnitSeconds, "Secondes"),
    (Key::DelayUnitMinutes, "Minutes et secondes"),
    (Key::DelaySecondsLabel, "Délai en secondes"),
    (Key::DelaySecondsHelp, "Secondes entières, de 0 à 1200."),
    (Key::DelayMinutesLabel, "Délai en MM:SS"),
    (
        Key::DelayMinutesHelp,
        "Minutes et secondes, de 00:00 à 20:00.",
    ),
    (Key::DelaySecondsValue, "{seconds}\u{a0}s"),
    (Key::DelaySliderName, "Délai, à la seconde"),
    (Key::DelayLess, "Une seconde de moins"),
    (Key::DelayMore, "Une seconde de plus"),
    (Key::DelayRevert, "Rétablir"),
    (Key::DelaySaved, "Enregistré."),
    (
        Key::DelayNotSaved,
        "Impossible d’enregistrer les réglages du délai\u{a0}: {reason}.",
    ),
    (Key::DelayErrorEmpty, "Saisissez un délai."),
    (Key::DelayErrorNegative, "Un délai ne peut pas être négatif."),
    (
        Key::DelayErrorFraction,
        "Un délai est un nombre entier de secondes.",
    ),
    (
        Key::DelayErrorAboveMaximum,
        "Un délai est d’au plus 1200 secondes (20:00).",
    ),
    (
        Key::DelayErrorSecondsField,
        "Les secondes de MM:SS vont de 00 à 59.",
    ),
    (
        Key::DelayErrorInvalid,
        "Saisissez des secondes entières ou MM:SS.",
    ),
    // A large drop.
    (
        Key::DelayDropQuestion,
        "Baisser le délai de {from} à {to}\u{a0}? La diffusion sera retenue moins longtemps.",
    ),
    (Key::DelayDropKeep, "Garder {from}"),
    (Key::DelayDropConfirm, "Baisser à {to}"),
    (Key::DelayDropSection, "Baisse du délai"),
    (Key::DelayDropAsk, "Demander avant une forte baisse"),
    (
        Key::DelayDropAskHelp,
        "Une baisse d’au moins 10 secondes qui divise le délai par deux, ou qui retire 5 minutes ou plus.",
    ),
    // The presets.
    (Key::DelayPresetsSection, "Vos préréglages"),
    (
        Key::DelayPresetsNone,
        "Aucun préréglage pour l’instant. Nommez le délai ci-dessus pour le garder.",
    ),
    (Key::DelayPresetNameLabel, "Nom du préréglage"),
    (
        Key::DelayPresetNameHelp,
        "Garde le délai ci-dessus sous ce nom, 32 caractères au plus.",
    ),
    (Key::DelayPresetAdd, "Ajouter le préréglage"),
    (Key::DelayPresetUse, "Utiliser"),
    (Key::DelayPresetUseName, "Utiliser {name}, {delay}"),
    (Key::DelayPresetRename, "Renommer"),
    (Key::DelayPresetRenameName, "Renommer {name}"),
    (Key::DelayPresetRenameLabel, "Nouveau nom"),
    (Key::DelayPresetRenameCancel, "Annuler"),
    (Key::DelayPresetDelete, "Supprimer"),
    (Key::DelayPresetDeleteName, "Supprimer {name}"),
    (Key::DelayPresetNameEmpty, "Nommez le préréglage."),
    (
        Key::DelayPresetNameTooLong,
        "Un nom de préréglage a 32 caractères au plus.",
    ),
    (
        Key::DelayPresetNameControl,
        "Un nom de préréglage tient sur une seule ligne.",
    ),
    (
        Key::DelayPresetNameTaken,
        "Un autre préréglage porte ce nom.",
    ),
    (
        Key::DelayPresetFull,
        "Vous avez 16 préréglages, le maximum. Supprimez-en un pour en ajouter un autre.",
    ),
    (Key::DelayPresetMissing, "Ce préréglage n’existe plus."),
    // Le dossier du fichier du délai (ADR-0242).
    (Key::DelayFolderSection, "Dossier du fichier du délai"),
    (Key::DelayFolderHelp, "Pendant un délai, le flux attend dans un fichier de ce dossier. Le fichier est supprimé quand le délai s’arrête."),
    (Key::DelayFolderReading, "Lecture du dossier…"),
    (Key::DelayFolderOriginDefault, "Par défaut\u{a0}: le dossier de cache d’Open Record."),
    (Key::DelayFolderNone, "Ce système n’indique aucun dossier de cache. Choisissez-en un."),
    (Key::DelayFolderFree, "{free}\u{a0}Go libres sur {total}\u{a0}Go sur ce disque."),
    (Key::DelayFolderFreeUnknown, "L’espace libre de ce disque n’a pas pu être lu."),
    (Key::DelayFolderChoose, "Choisir un dossier"),
    (Key::DelayFolderUseDefault, "Dossier par défaut"),
    (Key::DelayFolderUnavailable, "Le choix d’un dossier pour le délai n’est pas disponible dans cette version."),
];
