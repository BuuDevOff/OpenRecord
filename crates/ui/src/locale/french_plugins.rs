//! The French table of the Plugins page and of the plugins' permission
//! lines (ADR-0233).

use super::Key;

/// The keys of the Plugins page with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryPlugins, "Extensions"),
    (
        Key::CategoryPluginsSummary,
        "Les extensions installées, ce qu’elles peuvent faire et si elles tournent.",
    ),
    (
        Key::PluginsUnavailable,
        "Les extensions ne sont pas disponibles dans cette version.",
    ),
    (Key::PluginsInstalled, "Extensions installées"),
    (Key::PluginsReading, "Lecture des extensions installées…"),
    (Key::PluginsNone, "Aucune extension n’est installée."),
    (
        Key::PluginsNotRead,
        "Les extensions installées n’ont pas pu être lues dans le dossier des extensions.",
    ),
    (Key::PluginsBy, "Par {publisher}, version {version}"),
    (
        Key::PluginsRunsAsProgram,
        "S’exécute comme un programme sur cet ordinateur, avec vos droits.",
    ),
    (
        Key::PluginsRunsSandboxed,
        "S’exécute dans un bac à sable, dans Open Record.",
    ),
    (
        Key::PluginsRollback,
        "La version {version} est gardée pour revenir en arrière.",
    ),
    (Key::PluginsPermissions, "Autorisations"),
    (Key::PluginsNoPermissions, "Aucune autorisation."),
    (Key::PluginsStateOff, "Désactivée"),
    (Key::PluginsStateStarting, "Démarrage"),
    (Key::PluginsStateRunning, "En marche"),
    (
        Key::PluginsStateFaulted,
        "Arrêtée, redémarre bientôt ({faults} arrêts en 10 minutes)",
    ),
    (
        Key::PluginsStateQuarantined,
        "Désactivée après 4 arrêts en 10 minutes",
    ),
    (
        Key::PluginsLaterInstall,
        "Installer, mettre à jour et retirer des extensions depuis cette page.",
    ),
    (
        Key::PluginsLaterMedia,
        "Des extensions qui envoient images et son à Open Record.",
    ),
    (Key::PluginsSizeBytes, "{count} octets"),
    (Key::PluginsSizeKib, "{count} Kio"),
    (Key::PluginsSizeMib, "{count} Mio"),
    (Key::PluginsSizeGib, "{count} Gio"),
    (
        Key::PluginsConsentReadScenes,
        "Voir vos scènes et celle qui est à l’antenne",
    ),
    (
        Key::PluginsConsentSwitchScenes,
        "Changer la scène à l’antenne",
    ),
    (
        Key::PluginsConsentReadOutputState,
        "Voir si vous enregistrez ou diffusez, et leurs statistiques",
    ),
    (
        Key::PluginsConsentControlOutputs,
        "Démarrer et arrêter vos enregistrements et vos diffusions",
    ),
    (
        Key::PluginsConsentReadChat,
        "Lire les messages de votre chat",
    ),
    (
        Key::PluginsConsentSendChat,
        "Envoyer des messages dans le chat en votre nom",
    ),
    (Key::PluginsConsentNotify, "Afficher des notifications"),
    (
        Key::PluginsConsentStorage,
        "Garder jusqu’à {size} de ses propres données",
    ),
    (Key::PluginsConsentVideoSource, "Fournir une source vidéo"),
    (Key::PluginsConsentAudioSource, "Fournir une source audio"),
    (
        Key::PluginsConsentAudioEffect,
        "Traiter le son d’une piste audio",
    ),
    (
        Key::PluginsConsentVideoFilter,
        "Traiter la vidéo d’une source",
    ),
    (
        Key::SearchWordsPlugins,
        "Extensions, plugins, modules, autorisations, éditeur",
    ),
];
