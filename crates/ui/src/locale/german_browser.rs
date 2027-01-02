//! The German texts of `english_browser.rs`.

use super::Key;

/// The keys of the browser sources with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindBrowser, "Browser"),
    (Key::BrowserNoPage, "Keine Seite gewählt."),
    (Key::BrowserAddress, "Webadresse…"),
    (Key::BrowserFile, "Lokale Seite wählen…"),
    (Key::BrowserSize, "Größe…"),
    (Key::BrowserFps, "Bilder pro Sekunde"),
    (Key::BrowserCss, "Eigenes Stylesheet…"),
    (
        Key::BrowserMuted,
        "Die Seite läuft stumm: Der Ton wird weder aufgenommen noch gestreamt oder \
         abgespielt.",
    ),
    (Key::BrowserReload, "Seite neu laden"),
    (Key::BrowserSwitch, "Alle Browserquellen"),
    (Key::BrowserAddressField, "Webadresse, http oder https"),
    (
        Key::BrowserSizeField,
        "Breite und Höhe in Pixeln, etwa 1920×1080",
    ),
    (Key::BrowserCssField, "Stylesheet, \\n für eine neue Zeile"),
    (
        Key::BrowserNotChanged,
        "Einstellung nicht geändert. {reason}",
    ),
    (
        Key::BrowserRefusedScheme,
        "Nur Adressen mit http und https lassen sich öffnen. Für eine Datei wählen Sie \
         eine lokale Seite.",
    ),
    (
        Key::BrowserRefusedAddress,
        "Das ist keine Webadresse: Prüfen Sie den Namen der Website und lassen Sie \
         Leerzeichen und Benutzernamen weg.",
    ),
    (
        Key::BrowserRefusedLong,
        "Die Adresse ist länger als 2048 Byte.",
    ),
    (
        Key::BrowserRefusedFile,
        "Der Pfad dieser Datei ist nicht nutzbar.",
    ),
    (
        Key::BrowserRefusedSize,
        "Geben Sie zwei Seiten zwischen 16 und 4096 Pixeln ein, etwa 1920×1080.",
    ),
    (
        Key::BrowserRefusedFps,
        "Wählen Sie 1 bis 60 Bilder pro Sekunde.",
    ),
    (
        Key::BrowserRefusedCss,
        "Das Stylesheet ist länger als 8192 Byte oder enthält ein Steuerzeichen.",
    ),
    (
        Key::PageNoPage,
        "Wählen Sie eine Webseite oder eine lokale Datei.",
    ),
    (
        Key::PageNotInThisBuild,
        "Diese Version kann keine Webseiten darstellen.",
    ),
    (Key::PageTurnedOff, "Browserquellen sind ausgeschaltet."),
    (
        Key::PageRuntimeMissing,
        "Microsoft Edge WebView2 Runtime ist nicht installiert oder zu alt. Open Record \
         installiert es nicht.",
    ),
    (
        Key::PageBrowserMissing,
        "Es wurde kein Browser gefunden, der Webseiten darstellen kann. Installieren Sie \
         Chromium, Google Chrome, Microsoft Edge, Brave oder Vivaldi und laden Sie die \
         Seite dann neu.",
    ),
    (
        Key::PageNotLoaded,
        "Die Seite konnte nicht geladen werden. Es wird von Zeit zu Zeit erneut versucht.",
    ),
    (
        Key::PageFileMissing,
        "Die Datei der Seite wurde nicht gefunden. Sie wird von Zeit zu Zeit erneut \
         gesucht.",
    ),
    (
        Key::PageStopped,
        "Die Seite ist stehen geblieben; sie wird neu geöffnet.",
    ),
    (
        Key::PageStoppedTooOften,
        "Die Seite ist mehrmals stehen geblieben. Laden Sie sie neu.",
    ),
    (
        Key::PageTooMuchMemory,
        "Die Seite brauchte mehr Arbeitsspeicher als erlaubt und wurde geschlossen. Laden \
         Sie sie neu.",
    ),
    (
        Key::PageNotOpened,
        "Die Seite konnte nicht geöffnet werden. Laden Sie sie neu.",
    ),
];
