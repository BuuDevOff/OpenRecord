//! The German texts of `english_delay_control.rs`.

use super::Key;

/// The keys of the quick control with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DelayQuickOff, "Delay aus"),
    (Key::DelayQuickReady, "Delay, {delay}"),
    (Key::DelayQuickBuilding, "Aufbau, noch {left}"),
    (Key::DelayQuickBuildingUntimed, "Aufbau"),
    (Key::DelayQuickProtected, "Geschützt, {delay}"),
    (Key::DelayQuickProtectedTo, "Geschützt, {delay} → {target}"),
    (Key::DelayQuickPartly, "Teilweise geschützt, {delay}"),
    (Key::DelayQuickLowering, "Sinkt auf {delay}"),
    (Key::DelayQuickReturning, "Zurück zu live"),
    (Key::DelayQuickReconnecting, "Neuverbindung"),
    (Key::DelayQuickStopping, "Endet"),
    (
        Key::DelayQuickCatchingUp,
        "Sinkt auf {delay}, noch etwa {left}",
    ),
    (Key::DelayQuickFinishing, "Endet, noch {left}"),
    (Key::DelayQuickDegraded, "Gestört"),
    (Key::DelayQuickSuspended, "Ausgesetzt: kein Ersatz übrig"),
    (Key::DelayQuickStorageLost, "Gestört: kein Speicher"),
    (Key::DelayQuickNotProtected, "Ungeschützt"),
    (Key::DelayQuickProtectionOff, "Schutz aus"),
    (
        Key::DelayQuickProtectionRequested,
        "Schutz noch nicht aktiv",
    ),
    (Key::DelayQuickProtectionActive, "Schutz aktiv"),
    (
        Key::DelayQuickProtectionPartly,
        "Schutz nur auf den verzögerten Kanälen aktiv",
    ),
    (
        Key::DelayQuickProtectionViolated,
        "Schutz verletzt: Der Leckschutz hat ein Paket zurückgehalten",
    ),
    (
        Key::DelayQuickDetail,
        "Delay jetzt {current}, Ziel {target}",
    ),
    (
        Key::DelayQuickSentence,
        "{name}: {state}. {detail}. {protection}.",
    ),
    (Key::DelayQuickEach, "Delay pro Kanal"),
    (Key::DelayQuickMinutes, "{minutes}\u{a0}min"),
    (
        Key::DelayQuickMinutesSeconds,
        "{minutes}\u{a0}min {seconds}\u{a0}s",
    ),
    (Key::DelayPanelClose, "Sofort-Delay schließen"),
    (Key::DelayPanelField, "Delay in Sekunden"),
    (Key::DelayPanelSeconds, "Sekunden"),
    (Key::DelayPanelSlider, "Delay"),
    (Key::DelayPanelCommon, "Häufige Delays"),
    (Key::DelayPanelApplyTo, "Anwenden auf"),
    (Key::DelayPanelAll, "Alle Kanäle"),
    (Key::DelayPanelOne, "Nur ein Kanal"),
    (Key::DelayPanelNoDelay, "kein Delay"),
    (Key::DelayPanelChannelOff, "aus"),
    (
        Key::DelayPanelRelay,
        "Alle Kanäle: Das Relay gibt ihnen dasselbe Delay.",
    ),
    (
        Key::DelayPanelNoChannel,
        "Noch kein Kanal. Das Delay gilt dann für die, die Sie hinzufügen.",
    ),
    (
        Key::DelayPanelAllDelay,
        "Alle Kanäle senden {delay} später.",
    ),
    (Key::DelayPanelAllLive, "Alle Kanäle senden ohne Delay."),
    (
        Key::DelayPanelEach,
        "Jeder Kanal hat ein eigenes Delay. Ein hier gewähltes gilt für alle.",
    ),
    (Key::DelayPanelOneDelay, "{name} sendet {delay} später."),
    (Key::DelayPanelOneLive, "{name} sendet ohne Delay."),
    (Key::DelayPanelPlays, "{name} liegt {delay} zurück."),
    (
        Key::DelayPanelGoing,
        "{name} liegt {current} zurück, bald {delay}.",
    ),
    (Key::DelayPanelLiveNow, "{name} ist live ohne Delay."),
    (
        Key::DelayPanelSuspended,
        "{name} ist bis zum Ende des Streams ausgesetzt.",
    ),
    (
        Key::DelayPanelNotInStream,
        "{name} ist nicht in diesem Stream: Das Delay lässt sich jetzt nicht ändern.",
    ),
    (
        Key::DelayPanelRaised,
        "Der Wettkampfschutz hält mindestens {delay}.",
    ),
    (
        Key::DelayPanelBelow,
        "Das liegt unter dem Minimum des Wettkampfschutzes von {delay}.",
    ),
    (
        Key::DelayPanelEnter,
        "Eingabetaste drücken, um {delay} anzuwenden.",
    ),
    (Key::DelayPanelRelease, "Zum Anwenden loslassen."),
    (Key::DelayPanelSending, "Delay wird angewendet…"),
    (
        Key::DelayPanelQuestion,
        "Delay von {name} auf {delay} senken? Der Schutz sinkt damit deutlich.",
    ),
    (Key::DelayPanelMore, "Mehr"),
    (Key::DelayQuickPresetOff, "Aus"),
    (Key::DelayQuickLowerSection, "Wenn das Delay sinkt"),
    (Key::DelayQuickGradual, "Nach und nach"),
    (Key::DelayQuickSaveSkipped, "Übersprungenes speichern"),
    (Key::DelayQuickStopSection, "Stream beenden"),
    (Key::DelayQuickFinish, "Wartendes zeigen, dann beenden"),
    (
        Key::DelayQuickSaveAndStop,
        "Jetzt beenden, Wartendes speichern",
    ),
    (
        Key::DelayQuickFinishChannel,
        "{name}: Wartendes zeigen, dann beenden",
    ),
    (
        Key::DelayQuickSaveChannel,
        "{name}: jetzt beenden und Wartendes speichern",
    ),
    (Key::DelayQuickReturnToLive, "Zurück zu live"),
    (Key::DelayQuickEmergency, "Notfallschutz"),
    (
        Key::DelayQuickQuestion,
        "Delay auf {delay} senken? Der Schutz sinkt damit deutlich.",
    ),
    (Key::DelayQuickKeep, "Delay behalten"),
    (Key::DelayQuickLower, "Senken"),
    (
        Key::DelayQuickUnavailable,
        "Das Sofort-Delay läuft in dieser Version nicht.",
    ),
    (Key::DelayQuickRefused, "Nicht angewendet: {reason}"),
    (
        Key::DelayQuickNoDelay,
        "Wählen Sie zuerst ein Delay: Bisher wurde keines genutzt.",
    ),
    (Key::DelayQuickHeldBack, "Notfall: zurückgehalten"),
    (
        Key::DelayQuickLiveChannels,
        "Kanäle, die live und ohne Delay streamen: {count}.",
    ),
    (
        Key::DelayQuickBelowMinimum,
        "Öffentliche Kanäle unter dem Minimum des Wettkampfschutzes: {count}.",
    ),
    (
        Key::DelayQuickChannelsSuspended,
        "Kanäle, die ausgesetzt wurden, statt etwas zu früh zu senden: {count}. Beenden \
         Sie den Stream und gehen Sie erneut live, um sie zurückzuholen.",
    ),
];
