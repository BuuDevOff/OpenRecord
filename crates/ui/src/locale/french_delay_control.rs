//! The French table of the Instant Delay quick control of the transport
//! bar (ADR-0236). Same rules as `french.rs`.

use super::Key;

/// The keys of the quick control with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The state on the button, in words.
    (Key::DelayQuickOff, "Délai désactivé"),
    (Key::DelayQuickReady, "Prêt, {delay}"),
    (Key::DelayQuickBuilding, "Mise en place, encore {left}"),
    (Key::DelayQuickBuildingUntimed, "Mise en place"),
    (Key::DelayQuickProtected, "Protégé, {delay}"),
    (Key::DelayQuickProtectedTo, "Protégé, {delay} → {target}"),
    (Key::DelayQuickPartly, "Protégé en partie, {delay}"),
    (Key::DelayQuickLowering, "Baisse vers {delay}"),
    (Key::DelayQuickReturning, "Retour au direct"),
    (Key::DelayQuickReconnecting, "Reconnexion"),
    (Key::DelayQuickStopping, "Arrêt en cours"),
    (
        Key::DelayQuickCatchingUp,
        "Baisse à {delay}, encore {left} environ",
    ),
    (Key::DelayQuickFinishing, "Fin du direct, {left} restantes"),
    (Key::DelayQuickDegraded, "Dégradé"),
    (Key::DelayQuickSuspended, "Suspendu\u{a0}: plus aucun repli"),
    (Key::DelayQuickStorageLost, "Dégradé\u{a0}: sans stockage"),
    (Key::DelayQuickNotProtected, "Non protégé"),
    // The protection, in the accessible name.
    (Key::DelayQuickProtectionOff, "Protection désactivée"),
    (
        Key::DelayQuickProtectionRequested,
        "Protection pas encore active",
    ),
    (Key::DelayQuickProtectionActive, "Protection en vigueur"),
    (
        Key::DelayQuickProtectionPartly,
        "Protection en vigueur sur les chaînes avec délai seulement",
    ),
    (
        Key::DelayQuickProtectionViolated,
        "Protection rompue\u{a0}: le garde-fou a retenu un paquet",
    ),
    (
        Key::DelayQuickDetail,
        "Délai actuel {current}, cible {target}",
    ),
    (
        Key::DelayQuickSentence,
        "{name}\u{a0}: {state}. {detail}. {protection}.",
    ),
    // The menu.
    (
        Key::DelayQuickMenu,
        "Préréglages et commandes du délai instantané",
    ),
    (Key::DelayQuickPresets, "Préréglages"),
    (Key::DelayQuickPresetOff, "Désactivé"),
    (Key::DelayQuickLowerSection, "Quand le délai baisse"),
    (Key::DelayQuickGradual, "Petit à petit"),
    (Key::DelayQuickSaveSkipped, "Garder ce qui est sauté"),
    (Key::DelayQuickStopSection, "Arrêter le direct"),
    (Key::DelayQuickFinish, "Finir ce qui attend, puis arrêter"),
    (
        Key::DelayQuickSaveAndStop,
        "Arrêter et garder ce qui attend",
    ),
    (
        Key::DelayQuickFinishChannel,
        "{name}\u{a0}: finir ce qui attend, puis arrêter",
    ),
    (
        Key::DelayQuickSaveChannel,
        "{name}\u{a0}: arrêter et garder ce qui attend",
    ),
    (Key::DelayQuickReturnToLive, "Revenir au direct"),
    (Key::DelayQuickEmergency, "Protection d’urgence"),
    (
        Key::DelayQuickQuestion,
        "Baisser le délai à {delay}\u{a0}? La protection baisse beaucoup.",
    ),
    (Key::DelayQuickKeep, "Garder le délai"),
    (Key::DelayQuickLower, "Le baisser"),
    (
        Key::DelayQuickUnavailable,
        "Le délai instantané ne fonctionne pas dans cette version.",
    ),
    (Key::DelayQuickRefused, "Non appliqué\u{a0}: {reason}"),
    (
        Key::DelayQuickNoDelay,
        "Choisissez d’abord un délai\u{a0}: aucun n’a encore servi.",
    ),
    (Key::DelayQuickHeldBack, "Urgence\u{a0}: tout est retenu"),
    (
        Key::DelayQuickLiveChannels,
        "Chaînes en direct, sans délai\u{a0}: {count}.",
    ),
    (
        Key::DelayQuickBelowMinimum,
        "Chaînes publiques sous le minimum de la protection compétitive\u{a0}: {count}.",
    ),
    (
        Key::DelayQuickChannelsSuspended,
        "Chaînes suspendues plutôt que de rien envoyer trop tôt\u{a0}: {count}. Arrêtez le \
         direct, puis relancez-le pour les rétablir.",
    ),
];
