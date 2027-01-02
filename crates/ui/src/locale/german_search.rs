//! The German texts of `english_search.rs`.

use super::Key;

/// The keys of the Settings search with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SearchField, "Einstellungen suchen"),
    (Key::SearchResults, "Suchergebnisse"),
    (
        Key::SearchNone,
        "In den Einstellungen passt nichts zu „{query}“. Versuchen Sie ein anderes Wort.",
    ),
    (
        Key::SearchKeys,
        "Mit Auf und Ab wählen Sie ein Ergebnis, Eingabe öffnet es, Esc leert die Suche.",
    ),
    (Key::SearchWordsTheme, "Design, Theme, dunkel, hell, Farben"),
    (
        Key::SearchWordsGlass,
        "Transparenz, durchscheinend, Milchglas",
    ),
    (
        Key::SearchWordsDisplay,
        "Bildschirm, Größe, Zoom, Animation",
    ),
    (
        Key::SearchWordsOpacity,
        "Transparenz, durchsichtig, durchscheinend, Opazität",
    ),
    (
        Key::SearchWordsBlur,
        "Weichzeichnen, Blur, Milchglas, Hintergrund, dahinter",
    ),
    (
        Key::SearchWordsMaterial,
        "Acryl, Mica, Hintergrundbild, Blur",
    ),
    (Key::SearchWordsLight, "Umgebung, Farbe, Reflexe, Kanten"),
    (
        Key::SearchWordsGlow,
        "Lichtschein, Glanz, Halo, aktive Bedienelemente",
    ),
    (Key::SearchWordsOpaque, "Voll, ohne Glas, Transparenz, Opak"),
    (
        Key::SearchWordsOpaqueCanvases,
        "Vorschau, voll, Hintergrund, Canvas, Opak",
    ),
    (Key::SearchWordsPointer, "Maus, Cursor, Glanz"),
    (
        Key::SearchWordsScale,
        "Skalierung, Zoom, größer, kleiner, Text, Schrift",
    ),
    (Key::SearchWordsMotion, "Animation, Bewegung reduzieren"),
    (Key::SearchWordsPreviewQuality, "Auflösung, Leistung, Pixel"),
    (
        Key::SearchWordsLayout,
        "Layout, anordnen, Panels, Fokus, Mixer",
    ),
    (
        Key::SearchWordsSelection,
        "Spuren, Leinwände, Canvas, aufgenommen",
    ),
    (
        Key::SearchWordsClips,
        "Replay, letzte Momente, Spiel, Länge, Ton, Autostart",
    ),
    (
        Key::SearchWordsEncoder,
        "Codec, Bitrate, Qualität, H.264, HEVC, AV1, Grafikkarte",
    ),
    (
        Key::SearchWordsSources,
        "Mikrofon, Eingang, Anwendung, Spiel, hinzufügen, Verzögerung, Sync, Puffer, \
         Latenz",
    ),
    (
        Key::SearchWordsSystem,
        "Computer, GPU, Fähigkeiten, Treiber",
    ),
    (
        Key::SearchWordsOther,
        "OBS Studio, Streamlabs, Medal, Import, Profil, Szenensammlung, Clips",
    ),
    (
        Key::SearchWordsNotifications,
        "Hinweise, Meldungen, System, Windows, Hintergrund",
    ),
    (
        Key::SearchWordsBackground,
        "Global, Tastenkürzel, Shortcuts, Spiel, Hintergrund",
    ),
];
