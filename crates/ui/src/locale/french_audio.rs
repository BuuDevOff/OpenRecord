//! The French table of the audio views: the routing matrix and the
//! messages the routing views share.

use super::Key;

/// The keys of the audio views whose French text is the English one:
/// names and words French spells the same way.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::RoutingModeSimple,
    Key::SimpleMicrophones,
    Key::SimpleApplications,
];

/// The keys of the audio views with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What the routing views say about a change.
    (
        Key::RoutingPendingOne,
        "Le routage a 1\u{a0}problème à corriger\u{a0}; le moteur garde le dernier routage \
         valide.",
    ),
    (
        Key::RoutingPendingMany,
        "Le routage a {count}\u{a0}problèmes à corriger\u{a0}; le moteur garde le dernier \
         routage valide.",
    ),
    (
        Key::RoutingNotApplied,
        "La modification du routage n’a pas été appliquée\u{a0}: {error}",
    ),
    // The routing matrix.
    (
        Key::MatrixHint,
        "Les flèches déplacent, Espace connecte ou déconnecte, + et - changent le gain, \
         0 le remet à 0\u{a0}dB, F2 renomme la piste, Ctrl+Z annule.",
    ),
    (
        Key::MatrixUnavailable,
        "La matrice de routage n’est pas disponible",
    ),
    (Key::MatrixReading, "Lecture du routage audio"),
    (
        Key::MatrixReadingDetail,
        "La matrice s’affiche une fois le routage lu.",
    ),
    (Key::MatrixEmpty, "Rien à router pour l’instant"),
    (
        Key::MatrixEmptyDetail,
        "Ajoutez une source audio et une piste pour les relier ici.",
    ),
    (
        Key::MatrixName,
        "Matrice de routage\u{a0}: sources audio par pistes de sortie",
    ),
    (Key::MatrixCorner, "Sources \u{2192} Pistes"),
    (Key::MatrixCellName, "{source} vers {track}"),
    (Key::MatrixSaid, "{source} vers {track}\u{a0}: {state}"),
    (
        Key::MatrixGainReset,
        "Remettre le gain du point de croisement à 0\u{a0}dB",
    ),
    (
        Key::MatrixGainRaise,
        "Monter le gain du point de croisement de 1\u{a0}dB",
    ),
    (
        Key::MatrixGainLower,
        "Baisser le gain du point de croisement de 1\u{a0}dB",
    ),
    (Key::MatrixConnected, "connecté à {gain}"),
    (Key::MatrixConnectedMuted, "connecté à {gain}, coupé"),
    (Key::MatrixNotConnected, "non connecté"),
    (
        Key::MatrixThrough,
        "non connecté\u{a0}; l’atteint par {bus}",
    ),
    (
        Key::MatrixBadName,
        "Nommez la piste avec 1 à 64\u{a0}caractères, sans caractère de contrôle.",
    ),
    (Key::MatrixTrackName, "Nom de la piste"),
    (Key::MatrixRenameField, "Nom de {name}"),
    (Key::MatrixRenameTitle, "Renommer {name}"),
    (
        Key::MatrixNotRenamed,
        "La piste n’a pas été renommée\u{a0}: {error}",
    ),
    (
        Key::MatrixHistoryFailed,
        "Le routage n’a pas pu annuler ou rétablir\u{a0}: {error}",
    ),
    // The Simple and Advanced modes on the Audio page.
    (Key::RoutingModeName, "Mode de routage"),
    (Key::RoutingModeSimple, "Simple"),
    (Key::RoutingModeAdvanced, "Avancé"),
    (
        Key::RoutingModeSimpleCaption,
        "Chaque source avec son volume, sa coupure et les pistes qu’elle atteint. Une case \
         grisée est une piste que la source atteint par un bus\u{a0}; le mode Avancé la \
         modifie. Les modifications s’appliquent aussitôt.",
    ),
    (
        Key::RoutingModeAdvancedCaption,
        "Quelles sources alimentent quelles pistes directement, et avec quel gain. Un anneau \
         marque une source qui atteint une piste par un bus. Les modifications s’appliquent \
         aussitôt.",
    ),
    (
        Key::RoutingModeNotSaved,
        "Le mode reste en usage jusqu’à la fermeture d’Open Record\u{a0}: il n’a pas pu être \
         enregistré.",
    ),
    (Key::SimpleMicrophones, "Microphones"),
    (Key::SimpleDesktopAudio, "Audio du bureau"),
    (Key::SimpleApplications, "Applications"),
    (
        Key::SimpleSourceGone,
        "La source n’est plus dans le routage.",
    ),
    (Key::SimpleUnavailable, "Le routage n’est pas disponible"),
    (
        Key::SimpleReadingDetail,
        "Les sources s’affichent une fois le routage lu.",
    ),
    (
        Key::SimpleEmpty,
        "Aucun microphone, audio du bureau ni application",
    ),
    (
        Key::SimpleEmptyDetail,
        "Ajoutez une source dans la table de mixage, ou passez en mode Avancé.",
    ),
    (
        Key::SimpleHiddenOne,
        "{count}\u{a0}autre source du routage s’affiche en mode Avancé.",
    ),
    (
        Key::SimpleHiddenMany,
        "{count}\u{a0}autres sources du routage s’affichent en mode Avancé.",
    ),
    (Key::SimpleVolumeName, "Volume de {name}"),
    (Key::SimpleMuteName, "Couper {name}"),
    (Key::SimpleMuted, "Coupé"),
    (Key::SimpleMute, "Couper"),
    (
        Key::SimpleThroughName,
        "{source} vers {track}, par {bus}\u{a0}: à modifier en mode Avancé",
    ),
    (Key::SimpleVia, "par {bus}"),
];
