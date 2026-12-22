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
    (
        Key::PluginsStateNotStarted,
        "Activée, démarrera au prochain lancement normal",
    ),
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
        Key::PluginsConsentStreamOutput,
        "Recevoir votre direct, image et son, et l’envoyer ailleurs",
    ),
    (
        Key::PluginsConsentRunsAsProgram,
        "Cette extension s’exécute comme un programme sur cet ordinateur, avec vos droits. Elle peut lire et modifier vos fichiers et utiliser le réseau. Ne l’installez que si vous faites confiance à son éditeur.",
    ),
    (Key::PluginsConsentCheckBox, "Je comprends et je veux l’autoriser"),
    (Key::PluginsTurnOn, "Activer…"),
    (Key::PluginsTurnOff, "Désactiver"),
    (Key::PluginsTurningOn, "Activation…"),
    (Key::PluginsTurningOff, "Désactivation…"),
    (Key::PluginsConsentTitle, "Autoriser {name} à s’exécuter\u{a0}?"),
    (Key::PluginsConsentIntro, "{name}, de {publisher}, pourra\u{a0}:"),
    (Key::PluginsConsentNothing, "Elle ne demande aucune autorisation."),
    (Key::PluginsConsentAllow, "Autoriser et activer"),
    (Key::PluginsConsentCancel, "Annuler"),
    (Key::PluginsNotTurnedOn, "{name} n’a pas pu être activée\u{a0}: {reason}"),
    (Key::PluginsNotTurnedOff, "{name} n’a pas pu être désactivée\u{a0}: {reason}"),
    (Key::PluginsWhyUntrusted, "son paquet n’est pas signé par une clé de confiance."),
    (Key::PluginsWhyDamaged, "ses fichiers ont été modifiés depuis son installation."),
    (Key::PluginsWhyInvalid, "ce n’est pas une extension Open Record valide."),
    (Key::PluginsWhyIncompatible, "elle demande une autre version d’Open Record."),
    (Key::PluginsWhyWrongSystem, "elle ne fonctionne pas sur ce système."),
    (Key::PluginsWhyNotGranted, "elle demande des autorisations qui n’ont pas été accordées."),
    (Key::PluginsWhyNotInstalled, "elle n’est plus installée."),
    (Key::PluginsWhyStorage, "le dossier des extensions n’a pas pu être lu ou écrit."),
    (Key::PluginsNoticeStopped, "{name} s’est arrêtée de façon inattendue"),
    (Key::PluginsNoticeStoppedBody, "Open Record la redémarre dans un instant."),
    (Key::PluginsNoticeTurnedOff, "{name} a été désactivée"),
    (
        Key::PluginsNoticeTurnedOffBody,
        "Elle s’est arrêtée 4 fois en 10 minutes. Réactivez-la dans Paramètres > Extensions.",
    ),
    (Key::PluginsNoticeNotStarted, "{name} n’a pas pu démarrer"),
    (Key::PluginsNoticeNotStartedBody, "Elle a été désactivée\u{a0}: {reason}"),
    (Key::PluginsWhyUnsigned, "elle n’est pas signée\u{a0}: personne ne se porte garant de ses fichiers."),
    (Key::PluginsWhyRevoked, "le registre a retiré cette version."),
    (Key::PluginsWhyNewerFormat, "son paquet est dans un format plus récent, qui demande une version plus récente d’Open Record."),
    (
        Key::SearchWordsPlugins,
        "Extensions, plugins, modules, autorisations, éditeur",
    ),
];
