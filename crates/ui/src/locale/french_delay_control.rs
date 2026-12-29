//! The French table of the Instant Delay control of the transport bar and
//! its panel (ADR-0236, ADR-0420). Same rules as `french.rs`.

use super::Key;

/// The keys of the quick control with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The state on the button, in words.
    (Key::DelayQuickOff, "Délai désactivé"),
    (Key::DelayQuickReady, "Délai, {delay}"),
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
    // The panel.
    (Key::DelayQuickEach, "Délai par chaîne"),
    (Key::DelayQuickMinutes, "{minutes}\u{a0}min"),
    (
        Key::DelayQuickMinutesSeconds,
        "{minutes}\u{a0}min {seconds}\u{a0}s",
    ),
    (Key::DelayPanelClose, "Fermer le délai instantané"),
    (Key::DelayPanelField, "Délai en secondes"),
    (Key::DelayPanelSeconds, "secondes"),
    (Key::DelayPanelSlider, "Délai"),
    (Key::DelayPanelCommon, "Délais courants"),
    (Key::DelayPanelApplyTo, "Appliquer à"),
    (Key::DelayPanelAll, "Toutes les chaînes"),
    (Key::DelayPanelOne, "Une chaîne à la fois"),
    (Key::DelayPanelNoDelay, "sans délai"),
    (Key::DelayPanelChannelOff, "désactivée"),
    (
        Key::DelayPanelRelay,
        "Toutes les chaînes\u{a0}: le relais leur donne le même délai.",
    ),
    (
        Key::DelayPanelNoChannel,
        "Aucune chaîne pour l’instant. Le délai vaudra pour celles que vous ajouterez.",
    ),
    (
        Key::DelayPanelAllDelay,
        "Toutes les chaînes partent avec {delay} de retard.",
    ),
    (
        Key::DelayPanelAllLive,
        "Toutes les chaînes partent sans délai.",
    ),
    (
        Key::DelayPanelEach,
        "Chaque chaîne a son propre délai. Un délai choisi ici vaut pour toutes.",
    ),
    (
        Key::DelayPanelOneDelay,
        "{name} part avec {delay} de retard.",
    ),
    (Key::DelayPanelOneLive, "{name} part sans délai."),
    (Key::DelayPanelPlays, "{name} a {delay} de retard."),
    (
        Key::DelayPanelGoing,
        "{name} a {current} de retard, bientôt {delay}.",
    ),
    (Key::DelayPanelLiveNow, "{name} est en direct sans délai."),
    (
        Key::DelayPanelSuspended,
        "{name} est suspendue jusqu’à la fin du direct.",
    ),
    (
        Key::DelayPanelNotInStream,
        "{name} n’est pas dans ce direct\u{a0}: son délai ne peut pas changer maintenant.",
    ),
    (
        Key::DelayPanelRaised,
        "La protection compétitive garde au moins {delay}.",
    ),
    (
        Key::DelayPanelBelow,
        "C’est moins que le minimum de la protection compétitive, {delay}.",
    ),
    (
        Key::DelayPanelEnter,
        "Appuyez sur Entrée pour appliquer {delay}.",
    ),
    (Key::DelayPanelRelease, "Relâchez pour appliquer."),
    (Key::DelayPanelSending, "Application du délai…"),
    (
        Key::DelayPanelQuestion,
        "Baisser le délai de {name} à {delay}\u{a0}? La protection baisse beaucoup.",
    ),
    (Key::DelayPanelMore, "Plus"),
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
