//! The German texts of `english_setup.rs`.

use super::Key;

/// The keys of the installer with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SetupInstall, "Open Record installieren"),
    (Key::SetupUpdate, "Open Record aktualisieren"),
    (Key::SetupReinstall, "Open Record neu installieren"),
    (Key::SetupVersion, "Version {version}"),
    (
        Key::SetupVersionReplaces,
        "Version {version}, ersetzt {installed}",
    ),
    (Key::SetupCamera, "Virtuelle Kamera"),
    (
        Key::SetupCameraHelp,
        "Zeigt Ihre Szene als Webcam in Anrufen und anderen Apps.",
    ),
    (Key::SetupCameraNeeds, "Braucht Windows 11."),
    (Key::SetupDesktop, "Desktopverknüpfung"),
    (
        Key::SetupPermission,
        "Windows fragt einmal um Erlaubnis. Ihre Einstellungen und Aufnahmen bleiben.",
    ),
    (Key::SetupInstalling, "Open Record wird installiert…"),
    (Key::SetupUninstalling, "Open Record wird deinstalliert…"),
    (Key::SetupInstalled, "Open Record ist installiert"),
    (Key::SetupInstalledHelp, "Sie finden es im Startmenü."),
    (
        Key::SetupInstalledNoCamera,
        "Die virtuelle Kamera ließ sich nicht einrichten. Sie können sie später in Open \
         Record einschalten.",
    ),
    (Key::SetupUninstall, "Open Record deinstallieren"),
    (
        Key::SetupUninstallHelp,
        "Die App, ihre Verknüpfungen und ihre virtuelle Kamera werden entfernt. Ihre \
         Einstellungen und Aufnahmen bleiben.",
    ),
    (Key::SetupUninstalled, "Open Record ist deinstalliert"),
    (
        Key::SetupUninstalledHelp,
        "Ihre Einstellungen und Aufnahmen sind noch auf diesem Computer.",
    ),
    (
        Key::SetupUninstalledCamera,
        "Die virtuelle Kamera ließ sich nicht entfernen.",
    ),
    (
        Key::SetupNotInstalled,
        "Open Record wurde nicht installiert",
    ),
    (
        Key::SetupNotUninstalled,
        "Open Record wurde nicht deinstalliert",
    ),
    (
        Key::SetupRunning,
        "Open Record ist geöffnet. Schließen Sie es zuerst.",
    ),
    (
        Key::SetupCameraInUse,
        "Eine andere App nutzt die virtuelle Kamera. Schließen Sie sie und versuchen Sie \
         es erneut.",
    ),
    (
        Key::SetupNoSpace,
        "Auf dem Datenträger ist nicht genug Platz. Schaffen Sie Platz und versuchen Sie \
         es erneut.",
    ),
    (
        Key::SetupDeclined,
        "Windows hat Ihre Erlaubnis nicht erhalten, daher wurde nichts geändert.",
    ),
    (
        Key::SetupFailed,
        "Windows hat eine Änderung abgelehnt. Starten Sie den Computer neu und versuchen \
         Sie es erneut.",
    ),
    (Key::SetupStepTerms, "Bedingungen"),
    (Key::SetupTerms, "Nutzungsbedingungen"),
    (Key::SetupTermsTestTitle, "Eine Testversion"),
    (
        Key::SetupTermsAlpha,
        "Das ist eine Alpha in der Testphase: Funktionen können fehlen, sich ändern oder \
         versagen.",
    ),
    (
        Key::SetupTermsBeta,
        "Das ist eine Beta in der Testphase: Funktionen können sich noch ändern oder \
         versagen.",
    ),
    (Key::SetupTermsAsIsTitle, "Ohne Gewähr"),
    (
        Key::SetupTermsAsIs,
        "Open Record ist kostenlos und steht unter der MIT-Lizenz, ohne jede \
         Gewährleistung. Soweit das Gesetz es erlaubt, haften die Autoren nicht für \
         Verluste, etwa den einer Aufnahme.",
    ),
    (Key::SetupTermsUseTitle, "Was Sie aufnehmen"),
    (
        Key::SetupTermsUse,
        "Sie sind verantwortlich für das, was Sie aufnehmen und streamen: Einwilligung der \
         Beteiligten, Urheberrecht und die Regeln der Plattformen.",
    ),
    (Key::SetupTermsSentTitle, "Berichte und Statistiken"),
    (
        Key::SetupTermsSent,
        "Beim ersten Öffnen fragt Open Record, ob es Absturzberichte und Statistiken \
         senden darf. Ohne Ihr Ja wird nichts gesendet.",
    ),
    (
        Key::SetupTermsSentTest,
        "Diese Testversion braucht Ihre Absturzberichte und Statistiken. Sie fragt beim \
         ersten Öffnen: Ohne Ihr Ja wird nichts gesendet, und sie bleibt geschlossen.",
    ),
    (Key::SetupTermsDataTitle, "Ihre Daten"),
    (
        Key::SetupTermsData,
        "Nie Ihr Name, Ihre Schlüssel, Ihre Dateien oder was Sie aufnehmen. Ihre \
         IP-Adresse wird nicht gespeichert. Berichte werden nach 90 Tagen gelöscht, \
         Statistiken nach 25 Monaten.",
    ),
    (Key::SetupTermsMore, "Alles ansehen, was gesendet wird"),
    (Key::SetupTermsAccept, "Zustimmen und weiter"),
    (Key::SetupUpdating, "Open Record wird aktualisiert…"),
    (
        Key::SetupUpdatingHelp,
        "Open Record öffnet sich von selbst wieder. Stimmen Sie zu, wenn Windows fragt.",
    ),
    (Key::SetupActionInstall, "Installieren"),
    (Key::SetupActionUninstall, "Deinstallieren"),
    (Key::SetupActionOpen, "App öffnen"),
    (Key::SetupActionRetry, "Wiederholen"),
    (Key::SetupActionCancel, "Abbrechen"),
    (Key::SetupActionClose, "Schließen"),
    (
        Key::SetupTagline,
        "Aufnehmen, streamen und clippen in einem Studio.",
    ),
    (Key::SetupStepChoose, "Ihre Auswahl"),
    (Key::SetupStepInstall, "Installation"),
    (Key::SetupStepReady, "Fertig"),
    (
        Key::SetupWorkingHelp,
        "Das dauert ein paar Sekunden. Stimmen Sie zu, wenn Windows fragt.",
    ),
    (
        Key::SetupNext,
        "Beim ersten Öffnen hilft Open Record Ihnen:",
    ),
    (Key::SetupNextTheme, "Ein Design wählen"),
    (Key::SetupNextTour, "Sich im Studio zurechtfinden"),
    (Key::SetupNextChannels, "Ihre Kanäle hinzufügen"),
    (Key::SetupPlace, "Installieren in"),
    (Key::SetupPlaceHint, "Ein Ordner, etwa D:\\Apps"),
    (Key::SetupPlaceBrowse, "Durchsuchen…"),
    (Key::SetupPlaceChoose, "Auswählen"),
    (Key::SetupPlaceFinal, "Open Record kommt in {folder}"),
    (
        Key::SetupPlaceRoom,
        "Braucht {needs}. Auf {disk} sind {free} frei",
    ),
    (Key::SetupPlaceNeeds, "Braucht {needs}."),
    (
        Key::SetupPlaceShort,
        "Auf {disk} ist nicht genug Platz: Open Record braucht {needs}, {free} sind frei.",
    ),
    (
        Key::SetupPlaceNoWindow,
        "Windows hat sein Ordnerfenster nicht geöffnet. Schreiben Sie den Ordner in das \
         Feld.",
    ),
    (
        Key::SetupPlaceWritten,
        "Schreiben Sie einen vollständigen Ordner auf einem Datenträger dieses Computers, \
         etwa D:\\Apps.",
    ),
    (
        Key::SetupPlaceTooLong,
        "Dieser Pfad ist zu lang. Wählen Sie einen Ordner weiter oben auf dem Datenträger.",
    ),
    (
        Key::SetupPlaceDisk,
        "Das ist kein fest eingebauter Datenträger dieses Computers. Netzlaufwerke, \
         Wechseldatenträger und umgeleitete Laufwerke sind nicht erlaubt.",
    ),
    (
        Key::SetupPlaceFileSystem,
        "Dieser Datenträger merkt sich nicht, wer eine Datei ändern darf. Wählen Sie einen \
         mit NTFS.",
    ),
    (
        Key::SetupPlaceProtected,
        "Im Windows-Ordner und in den Ordnern der Benutzerkonten wird nichts installiert. \
         Wählen Sie einen anderen Ordner.",
    ),
    (
        Key::SetupPlaceLink,
        "Dieser Pfad führt über eine Verknüpfung oder einen verkürzten Namen. Schreiben \
         Sie den echten Pfad des Ordners.",
    ),
    (
        Key::SetupPlaceOpen,
        "Programme ohne Administratorrechte können diesen Ordner oder einen darüber \
         ändern. Wählen Sie die oberste Ebene eines Datenträgers, etwa D:\\, oder einen \
         Ordner, den nur Administratoren ändern können.",
    ),
    (
        Key::SetupPlaceTaken,
        "Dieser Ordner enthält etwas anderes. Wählen Sie einen leeren Ordner oder einen, \
         den es noch nicht gibt.",
    ),
    (Key::SetupActionChoose, "Anderen Ordner wählen"),
];
