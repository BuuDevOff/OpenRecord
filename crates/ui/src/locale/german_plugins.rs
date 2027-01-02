//! The German texts of `english_plugins.rs`.

use super::Key;

/// The keys of the Plugins page with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryPlugins, "Plugins"),
    (
        Key::CategoryPluginsSummary,
        "Installierte Plugins, was sie dürfen und ob sie laufen.",
    ),
    (
        Key::PluginsUnavailable,
        "Plugins sind nicht nutzbar: Der Datenordner in Ihrem Einstellungsordner ließ sich \
         nicht öffnen oder lesen. Open Record versucht es beim nächsten Start erneut.",
    ),
    (Key::PluginsInstalled, "Installierte Plugins"),
    (Key::PluginsReading, "Installierte Plugins werden gelesen…"),
    (Key::PluginsNone, "Kein Plugin installiert."),
    (
        Key::PluginsNotRead,
        "Die installierten Plugins konnten nicht aus dem Plugin-Ordner gelesen werden.",
    ),
    (Key::PluginsBy, "Von {publisher}, Version {version}"),
    (
        Key::PluginsRunsAsProgram,
        "Läuft als Programm auf diesem Computer, mit Ihren Rechten.",
    ),
    (
        Key::PluginsRunsSandboxed,
        "Läuft in einer Sandbox in Open Record.",
    ),
    (
        Key::PluginsRunsAsScript,
        "Ein Skript. Läuft in einer Sandbox, nur mit den Berechtigungen unten.",
    ),
    (
        Key::PluginsRunsOnTheCard,
        "Läuft auf Ihrer Grafikkarte, von Open Record geprüft",
    ),
    (
        Key::PluginsRollback,
        "Version {version} bleibt zum Zurückgehen erhalten.",
    ),
    (Key::PluginsPermissions, "Berechtigungen"),
    (Key::PluginsNoPermissions, "Keine Berechtigung."),
    (Key::PluginsStateOff, "Aus"),
    (
        Key::PluginsStateNotStarted,
        "Ein, startet beim nächsten normalen Start",
    ),
    (Key::PluginsStateStarting, "Startet"),
    (Key::PluginsStateRunning, "Läuft"),
    (
        Key::PluginsStateFaulted,
        "Angehalten, startet bald neu ({faults} Abbrüche in 10 Minuten)",
    ),
    (
        Key::PluginsStateQuarantined,
        "Ausgeschaltet nach 4 Abbrüchen in 10 Minuten",
    ),
    (Key::PluginsSizeBytes, "{count} Byte"),
    (Key::PluginsSizeKib, "{count}\u{a0}KiB"),
    (Key::PluginsSizeMib, "{count}\u{a0}MiB"),
    (Key::PluginsSizeGib, "{count}\u{a0}GiB"),
    (
        Key::PluginsConsentReadScenes,
        "Ihre Szenen sehen und welche live ist",
    ),
    (
        Key::PluginsConsentSwitchScenes,
        "Die Szene auf Sendung wechseln",
    ),
    (
        Key::PluginsConsentReadOutputState,
        "Sehen, ob Sie aufnehmen oder streamen, samt Statistik",
    ),
    (
        Key::PluginsConsentControlOutputs,
        "Ihre Aufnahmen und Streams starten und beenden",
    ),
    (
        Key::PluginsConsentReadChat,
        "Die Nachrichten Ihres Chats lesen",
    ),
    (
        Key::PluginsConsentSendChat,
        "In Ihrem Namen Chatnachrichten senden",
    ),
    (Key::PluginsConsentNotify, "Benachrichtigungen anzeigen"),
    (
        Key::PluginsConsentStorage,
        "Bis zu {size} eigene Daten aufbewahren",
    ),
    (
        Key::PluginsConsentVideoSource,
        "Eine Videoquelle bereitstellen",
    ),
    (
        Key::PluginsConsentAudioSource,
        "Eine Audioquelle bereitstellen",
    ),
    (
        Key::PluginsConsentAudioEffect,
        "Den Ton einer Audiospur verarbeiten",
    ),
    (
        Key::PluginsConsentVideoFilter,
        "Das Video einer Quelle verarbeiten",
    ),
    (
        Key::PluginsConsentStreamOutput,
        "Ihren Livestream mit Bild und Ton empfangen und anderswohin senden",
    ),
    (
        Key::PluginsConsentReadViewers,
        "Sehen, wie viele Leute Ihre Streams ansehen",
    ),
    (
        Key::PluginsConsentGpuFilter,
        "Das Bild einer Quelle auf Ihrer Grafikkarte ändern, ohne es zu sehen",
    ),
    (
        Key::PluginsConsentAudioAnalysis,
        "Pegel, Frequenzen und Wellenform Ihres Tons kennen, bis zu 60-mal pro Sekunde. \
         Das verrät, wann jemand spricht, und ein Plugin, das alles behält, könnte den Ton \
         grob nachbilden.",
    ),
    (
        Key::PluginsConsentRunsAsProgram,
        "Dieses Plugin läuft als Programm auf diesem Computer mit Ihren Rechten. Es kann \
         Ihre Dateien lesen und ändern und das Netzwerk nutzen. Installieren Sie es nur, \
         wenn Sie seinem Herausgeber vertrauen.",
    ),
    (
        Key::PluginsConsentRunsSandboxed,
        "Dieses Plugin läuft in einer Sandbox: Es kann nur, was oben steht. Es kann weder \
         Ihre Dateien lesen noch das Netzwerk nutzen.",
    ),
    (
        Key::PluginsConsentCheckBox,
        "Ich verstehe das und möchte es erlauben",
    ),
    (Key::PluginsTurnOn, "Einschalten…"),
    (Key::PluginsTurnOff, "Ausschalten"),
    (Key::PluginsTurningOn, "Schaltet ein…"),
    (Key::PluginsTurningOff, "Schaltet aus…"),
    (Key::PluginsConsentTitle, "{name} erlauben?"),
    (
        Key::PluginsConsentIntro,
        "{name} von {publisher} kann dann:",
    ),
    (
        Key::PluginsConsentNothing,
        "Es verlangt keine Berechtigung.",
    ),
    (Key::PluginsConsentAllow, "Erlauben und einschalten"),
    (Key::PluginsConsentCancel, "Abbrechen"),
    (
        Key::PluginsNotTurnedOn,
        "{name} ließ sich nicht einschalten: {reason}",
    ),
    (
        Key::PluginsNotTurnedOff,
        "{name} ließ sich nicht ausschalten: {reason}",
    ),
    (
        Key::PluginsWhyUntrusted,
        "sein Paket ist mit keinem Schlüssel signiert, dem Sie vertrauen.",
    ),
    (
        Key::PluginsWhyDamaged,
        "die Dateien wurden seit der Installation verändert.",
    ),
    (
        Key::PluginsWhyInvalid,
        "es ist kein gültiges Plugin für Open Record.",
    ),
    (
        Key::PluginsWhyIncompatible,
        "es braucht eine andere Version von Open Record.",
    ),
    (
        Key::PluginsWhyWrongSystem,
        "es läuft nicht auf diesem System.",
    ),
    (
        Key::PluginsWhyNotGranted,
        "es braucht Berechtigungen, die Sie für diese Version nicht erlaubt haben. \
         Installieren Sie es neu aus seiner Datei, um sie zu erlauben.",
    ),
    (
        Key::PluginsWhyNotInstalled,
        "es ist nicht mehr installiert.",
    ),
    (
        Key::PluginsWhyStorage,
        "der Plugin-Ordner war nicht lesbar oder beschreibbar.",
    ),
    (
        Key::PluginsWhyNoScriptHost,
        "das Programm, das Skripte ausführt, fehlt. Installieren Sie Open Record neu.",
    ),
    (Key::PluginsNoticeStopped, "{name} wurde unerwartet beendet"),
    (
        Key::PluginsNoticeStoppedBody,
        "Open Record startet es gleich neu.",
    ),
    (
        Key::PluginsNoticeStoppedWhy,
        "Das Plugin hat diesen Fehler gemeldet: {reason}\nOpen Record startet es gleich \
         neu.",
    ),
    (Key::PluginsNoticeTurnedOff, "{name} wurde ausgeschaltet"),
    (
        Key::PluginsNoticeTurnedOffBody,
        "Es ist in 10 Minuten 4-mal abgebrochen. Schalten Sie es unter Einstellungen > \
         Plugins wieder ein.",
    ),
    (
        Key::PluginsNoticeTurnedOffWhy,
        "Es ist in 10 Minuten 4-mal mit diesem Fehler abgebrochen: {reason}\nSchalten Sie \
         es unter Einstellungen > Plugins wieder ein.",
    ),
    (
        Key::PluginsNoticeNotStarted,
        "{name} ließ sich nicht starten",
    ),
    (
        Key::PluginsNoticeNotStartedBody,
        "Es wurde ausgeschaltet: {reason}",
    ),
    (
        Key::PluginsWhyUnsigned,
        "es ist nicht signiert, daher bürgt niemand für seine Dateien.",
    ),
    (
        Key::PluginsWhyRevoked,
        "das Verzeichnis hat diese Version zurückgezogen.",
    ),
    (
        Key::PluginsWhyNewerFormat,
        "das Paket hat ein neueres Format, das eine neuere Version von Open Record \
         braucht.",
    ),
    (Key::PluginsInstallTitle, "Plugin installieren"),
    (
        Key::PluginsInstallBody,
        "Wählen Sie eine .orplugin-Datei oder openrecord-plugin.json im Ordner des \
         Plugins. Sie sehen vor der Installation, was es verlangt.",
    ),
    (
        Key::PluginsInstallNoTrust,
        "Sie vertrauen noch keinem Herausgeber: Sie werden vor jeder Installation gewarnt. \
         Um einem zu vertrauen, tragen Sie seinen Schlüssel in plugin-trust.json in Ihrem \
         Plugin-Ordner ein und starten neu.",
    ),
    (
        Key::PluginsTrustUnreadable,
        "Die Datei plugin-trust.json in Ihrem Plugin-Ordner war nicht lesbar, daher wird \
         niemandem vertraut und jedes Plugin abgelehnt. Korrigieren Sie die Datei und \
         starten Sie Open Record neu. Jeder Schlüssel hat 64 hexadezimale Ziffern in \
         Kleinschreibung und steht nur einmal da.",
    ),
    (
        Key::MarketplaceTrustUnreadable,
        "Die Liste derer, denen Sie vertrauen, war nicht lesbar",
    ),
    (Key::PluginsInstallButton, "Aus Datei installieren…"),
    (Key::PluginsOpenFolder, "Plugin-Ordner öffnen"),
    (Key::PluginsInstallPick, "Prüfen"),
    (Key::PluginsInstallChecking, "Plugin wird geprüft…"),
    (Key::PluginsInstalling, "Wird installiert…"),
    (
        Key::PluginsInstallNoDialog,
        "Es wurde nichts installiert: Das Auswahlfenster ging nicht auf.",
    ),
    (Key::PluginsReviewNew, "{name} installieren?"),
    (
        Key::PluginsReviewUpdate,
        "{name} von Version {from} auf {version} aktualisieren?",
    ),
    (
        Key::PluginsReviewRepair,
        "{name} {version} neu installieren?",
    ),
    (
        Key::PluginsReviewOlder,
        "{name} {from} durch die ältere Version {version} ersetzen?",
    ),
    (Key::PluginsReviewIdentifier, "Kennung: {id}"),
    (
        Key::PluginsReviewSignedByPublisher,
        "Mit einem Schlüssel signiert, dem Sie vertrauen, geführt als {signer}.",
    ),
    (
        Key::PluginsReviewSignedRegistry,
        "Signiert und im Verzeichnis geführt.",
    ),
    (
        Key::PluginsReviewUnsigned,
        "Nicht signiert: Niemand bürgt dafür.",
    ),
    (
        Key::PluginsReviewUnknownKey,
        "Mit unbekanntem Schlüssel signiert: Niemand bürgt dafür.",
    ),
    (
        Key::PluginsReviewUnvouched,
        "Niemand hat dieses Plugin geprüft, und es könnte schädlich sein. Installieren Sie \
         es nur, wenn Sie wissen, woher es kommt.",
    ),
    (
        Key::PluginsReviewUnvouchedBox,
        "Ich verstehe das Risiko und möchte es installieren",
    ),
    (Key::PluginsReviewAdded, "{permission} (neu)"),
    (
        Key::PluginsReviewStaysOff,
        "Es wird ausgeschaltet installiert. Sie schalten es in der Liste unten ein.",
    ),
    (
        Key::PluginsStoppedFirst,
        "Es ist an: Es wird zuerst beendet und dann neu gestartet.",
    ),
    (Key::PluginsReviewAllow, "Erlauben und installieren"),
    (
        Key::PluginsDoneInstalled,
        "{name} {version} ist installiert.",
    ),
    (
        Key::PluginsDoneInstalledOn,
        "{name} {version} ist installiert und startet neu.",
    ),
    (
        Key::PluginsNotInstalled,
        "Es wurde nichts installiert: {reason}",
    ),
    (
        Key::PluginsNotInstalledOther,
        "Es wurde nichts installiert: Diese Datei ist für {other}, nicht für {name}.",
    ),
    (
        Key::PluginsWhyPackageUntrusted,
        "die Signatur passt nicht zu den Dateien, oder das Verzeichnis ordnet die Kennung \
         einem anderen Herausgeber zu.",
    ),
    (
        Key::PluginsWhyPackageDamaged,
        "eine Datei darin fehlt, kam hinzu oder wurde nach dem Signieren geändert.",
    ),
    (
        Key::PluginsWhyPackageInvalid,
        "das ist kein Plugin für Open Record. Wählen Sie eine Datei mit der Endung \
         .orplugin oder openrecord-plugin.json im Ordner des Plugins.",
    ),
    (Key::PluginsUpdateButton, "Aus Datei aktualisieren…"),
    (Key::PluginsRollBackButton, "Zurück zu {version}…"),
    (Key::PluginsRollBackTitle, "Zurück zu {name} {version}?"),
    (
        Key::PluginsRollBackBody,
        "Version {current} wird entfernt. Braucht Version {version} eine Berechtigung, die \
         {current} nicht verlangt hat, bleibt das Plugin aus.",
    ),
    (Key::PluginsRollBackConfirm, "Zurück"),
    (Key::PluginsRollingBack, "Geht zurück…"),
    (
        Key::PluginsDoneRolledBack,
        "{name} ist wieder auf Version {version}.",
    ),
    (
        Key::PluginsRolledBackOff,
        "{name} ist wieder auf der früheren Version und bleibt aus: Es braucht eine \
         Berechtigung, die die entfernte Version nicht verlangt hat. Installieren Sie es \
         aus seiner Datei, um sie zu erlauben.",
    ),
    (
        Key::PluginsNotRolledBack,
        "{name} konnte nicht zurückgehen: {reason}",
    ),
    (
        Key::PluginsFilesUnreadable,
        "{id} ist installiert, aber seine Dateien sind nicht lesbar. Installieren Sie es \
         neu aus seiner Datei oder deinstallieren Sie es.",
    ),
    (Key::PluginsUninstallButton, "Deinstallieren…"),
    (Key::PluginsUninstallTitle, "{name} deinstallieren?"),
    (
        Key::PluginsUninstallBody,
        "Seine Dateien werden aus dem Plugin-Ordner entfernt. Der Ordner, aus dem Sie es \
         installiert haben, bleibt unberührt.",
    ),
    (
        Key::PluginsUninstallStops,
        "Es ist an: Es wird zuerst beendet.",
    ),
    (
        Key::PluginsUninstallData,
        "Auch seine gespeicherten Daten löschen",
    ),
    (Key::PluginsUninstallConfirm, "Deinstallieren"),
    (Key::PluginsUninstalling, "Wird deinstalliert…"),
    (
        Key::PluginsDoneUninstalled,
        "{name} ist deinstalliert. Seine gespeicherten Daten bleiben.",
    ),
    (
        Key::PluginsDoneUninstalledData,
        "{name} ist deinstalliert, seine gespeicherten Daten sind gelöscht.",
    ),
    (
        Key::PluginsNotUninstalled,
        "{name} konnte nicht ganz entfernt werden: {reason}",
    ),
    (Key::PluginsNewsTitle, "Neues aus Ihrem Verzeichnis"),
    (
        Key::PluginsNewsNone,
        "Die zuletzt geladene Liste hat kein Update für Ihre Plugins und zieht keines \
         davon zurück.",
    ),
    (
        Key::PluginsNewsUpdate,
        "{name} {version} ist verfügbar. Sie haben Version {from}.",
    ),
    (
        Key::PluginsNewsWithdrawn,
        "Das Verzeichnis hat {name} {version} zurückgezogen. Open Record hat es \
         ausgeschaltet, und diese Version lässt sich nicht wieder einschalten.",
    ),
    (Key::PluginsNewsCheck, "Nach Updates suchen"),
    (
        Key::SearchWordsPlugins,
        "Erweiterungen, Add-ons, Berechtigungen, Herausgeber, installieren, aktualisieren, \
         zurückgehen, deinstallieren",
    ),
];
