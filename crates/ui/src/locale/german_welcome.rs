//! The German texts of `english_welcome.rs`.

use super::Key;

/// The keys of the first steps with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::WelcomeName, "Erste Schritte"),
    (Key::WelcomeStepTheme, "Design"),
    (Key::WelcomeStepTour, "Rundgang"),
    (Key::WelcomeStepChannels, "Kanäle"),
    (Key::WelcomeTheme, "Wählen Sie Ihr Design"),
    (
        Key::WelcomeThemeHelp,
        "Es wechselt sofort. Glas, Licht und Unschärfe finden Sie in den Einstellungen auf \
         der Seite „Aussehen“.",
    ),
    (Key::WelcomeDark, "Dunkel"),
    (Key::WelcomeLight, "Hell"),
    (Key::WelcomePlace, "{at} von {count}"),
    (Key::WelcomeScenes, "Szene zusammenstellen"),
    (
        Key::WelcomeScenesHelp,
        "Eine Szene ist, was Ihr Publikum sieht. Klicken Sie unter „Quellen“ auf \
         „Hinzufügen“, um ein Spiel, einen Bildschirm, eine Webcam oder ein Bild \
         einzusetzen.",
    ),
    (Key::WelcomeSound, "Ton prüfen"),
    (
        Key::WelcomeSoundHelp,
        "Jeder Ton hat einen Kanalzug im Audiomixer. Sprechen Sie: Der Pegel Ihres \
         Mikrofons muss sich bewegen. Wenn nicht, öffnen Sie dort „Geräte“.",
    ),
    (Key::WelcomeRecord, "Aufnehmen oder Clip behalten"),
    (
        Key::WelcomeRecordHelp,
        "„Aufnehmen“ speichert alles auf diesem Computer. Sind Clips in den Einstellungen \
         eingeschaltet, hält eine Taste fest, was gerade passiert ist.",
    ),
    (Key::WelcomeLive, "Überall live gehen"),
    (
        Key::WelcomeLiveHelp,
        "Schalten Sie die gewünschten Kanäle ein und klicken Sie auf „Live gehen“. Alle \
         bekommen den Stream zur selben Zeit.",
    ),
    (Key::WelcomeChannels, "Ihre Kanäle hinzufügen"),
    (
        Key::WelcomeChannelsHelp,
        "Melden Sie sich an, und der Kanal ist bereit, oder fügen Sie seinen \
         Streamschlüssel ein. Ihre Schlüssel bleiben auf diesem Computer.",
    ),
    (
        Key::WelcomeKeysHelp,
        "Fügen Sie den Streamschlüssel jeder Plattform ein. Ihre Schlüssel bleiben auf \
         diesem Computer.",
    ),
    (Key::WelcomeAsk, "Absturzberichte und Statistiken senden?"),
    (
        Key::WelcomeAskHelp,
        "Sie helfen uns, Bugs zu beheben und die App zu verbessern. Ohne Ihr Ja wird \
         nichts gesendet.",
    ),
    (
        Key::WelcomeAskReports,
        "Der Fehler und wo er im Programm auftrat: dazu die letzten Zeilen des Protokolls \
         und Ihre Versionen von App und System.",
    ),
    (
        Key::WelcomeAskStatistics,
        "Wie jede Aufnahme oder jeder Stream lief: die Teile Ihres Computers, die \
         Videoeinstellungen, die Arten von Quellen und Plattformen, die Verluste.",
    ),
    (
        Key::WelcomeAskUsage,
        "Wie oft und wie lange Sie die App nutzen, während Sie sie nutzen, mit Sprache und \
         Design.",
    ),
    (
        Key::WelcomeAskChange,
        "Unter Einstellungen > Datenschutz können Sie jedes einzeln wählen und Ihre \
         Meinung ändern.",
    ),
    (
        Key::WelcomeAskNeeded,
        "Diese Beta braucht sie: Ohne Ihr Ja wird nichts gesendet, und die App bleibt \
         geschlossen.",
    ),
    (
        Key::WelcomeAskNeededChange,
        "Sie können das unter Einstellungen > Datenschutz beenden. Diese Beta schließt \
         dann, bis Sie es wieder einschalten.",
    ),
    (Key::ClosedTitle, "Diese Testversion braucht Ihre Berichte"),
    (
        Key::ClosedHelp,
        "Jetzt wird nichts gesendet. Um diese Beta zu nutzen, erlauben Sie Absturzberichte \
         und Statistiken.",
    ),
    (
        Key::ClosedStable,
        "Stabile Versionen lassen Ihnen die Wahl.",
    ),
    (Key::ClosedQuit, "Beenden"),
    (Key::PrivacySending, "Berichte und Statistiken"),
    (Key::PrivacyMore, "Mehr auf der Website"),
    (Key::WelcomeAskYes, "Ja, senden"),
    (Key::WelcomeAskNo, "Nein, nichts senden"),
    (Key::WelcomeSkip, "Auslassen"),
    (Key::WelcomePassTour, "Rundgang auslassen"),
    (Key::WelcomeBack, "Zurück"),
    (Key::WelcomeNext, "Weiter"),
    (Key::WelcomeFinish, "Studio öffnen"),
    (Key::WelcomeAgain, "Erneut zeigen"),
    (
        Key::WelcomeAgainHelp,
        "Das Design, ein kurzer Rundgang durchs Studio und Ihre Kanäle.",
    ),
];
