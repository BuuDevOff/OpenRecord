//! The German texts of `english_processing.rs`.

use super::Key;

/// The keys of the section with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProcessingSection, "Grafikkarte und Threads"),
    (
        Key::ProcessingUnavailable,
        "In dieser Version lassen sich Grafikkarte und Threads nicht wählen.",
    ),
    (Key::ProcessingReading, "Grafikkarten werden aufgelistet."),
    (Key::ProcessingNotRead, "Nicht lesbar: {reason}"),
    (Key::ProcessingNotSaved, "Nicht gespeichert: {reason}"),
    (
        Key::ProcessingApplies,
        "Gilt ab der nächsten Aufnahme oder dem nächsten Stream.",
    ),
    (Key::ProcessingAutomatic, "Automatisch"),
    (Key::ProcessingCard, "Grafikkarte für Aufnahme und Stream"),
    (
        Key::ProcessingCardHelp,
        "Setzt die Szene zusammen und encodiert sie. Lässt sich auf der Karte kein Encoder \
         öffnen, übernimmt der Software-Encoder.",
    ),
    (Key::ProcessingCardNumbered, "{name} (Nr.\u{a0}{number})"),
    (Key::ProcessingCardGone, "Gewählte Karte, fehlt"),
    (
        Key::ProcessingCardGoneHelp,
        "Die gewählte Grafikkarte ist zurzeit nicht in diesem Computer. Bis sie zurück \
         ist, gilt die automatische Wahl.",
    ),
    (
        Key::ProcessingOneCard,
        "Dieser Computer hat eine Grafikkarte: {name}. Es gibt nichts zu wählen.",
    ),
    (
        Key::ProcessingNoCard,
        "Es wurde keine Grafikkarte gefunden: Der Prozessor setzt die Szene zusammen.",
    ),
    (
        Key::ProcessingCardsNotListed,
        "Die Grafikkarten konnten nicht aufgelistet werden: {reason}",
    ),
    (Key::ProcessingThreads, "Threads des Software-Encoders"),
    (
        Key::ProcessingThreadsHelp,
        "Nur wenn der Prozessor encodiert. Weniger Threads lassen mehr für Ihr Spiel \
         übrig, können aber Frames kosten.",
    ),
];
