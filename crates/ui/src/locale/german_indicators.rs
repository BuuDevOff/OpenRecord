//! The German texts of `english_indicators.rs`.

use super::Key;

/// The keys of the indicators with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::IndicatorNameEncoder, "Encoder"),
    (Key::IndicatorNameMemory, "RAM"),
    (Key::IndicatorNameVram, "Videospeicher"),
    (Key::IndicatorNameDropped, "verlorene Frames"),
    (Key::IndicatorNameDisk, "Datenträger"),
    (Key::IndicatorSpoken, "{name} {value}"),
    (Key::IndicatorSpokenHigh, "{name} {value}, hoch"),
    (Key::IndicatorSpokenVeryHigh, "{name} {value}, sehr hoch"),
    (Key::IndicatorJoin, "{first}; {second}"),
    (
        Key::IndicatorReadout,
        "Open Record nutzt {figures}. Zeigt Einzelheiten.",
    ),
    (Key::IndicatorAlsoHigh, "Auch hoch: {figures}."),
    (Key::IndicatorCaptionEncoder, "Enc"),
    (Key::IndicatorCaptionDropped, "Verlust"),
    (Key::IndicatorCaptionDisk, "Platte"),
    (Key::IndicatorProcessor, "der Prozessor"),
    (
        Key::IndicatorBusiestEngine,
        "die am stärksten genutzte Einheit",
    ),
    (
        Key::IndicatorBusyVeryHigh,
        "{label}: {what} ist insgesamt zu {system} ausgelastet; Frames gehen \
         wahrscheinlich verloren. Schließen Sie andere Apps oder senken Sie die \
         Ausgabeeinstellungen.",
    ),
    (
        Key::IndicatorBusyHigh,
        "{label}: {what} ist insgesamt zu {system} ausgelastet; Frames können verloren \
         gehen. Schließen Sie andere Apps oder senken Sie die Ausgabeeinstellungen.",
    ),
    (
        Key::IndicatorBusyBoth,
        "{label}: Open Record nutzt {value}; {what} ist insgesamt zu {system} ausgelastet.",
    ),
    (Key::IndicatorBusyOwn, "{label}: Open Record nutzt {value}."),
    (
        Key::IndicatorBusySystem,
        "{label}: {what} ist insgesamt zu {system} ausgelastet.",
    ),
    (Key::IndicatorUnmeasured, "{label}: nicht gemessen."),
    (
        Key::IndicatorMemoryInUse,
        "{used} von {total} auf diesem Computer belegt",
    ),
    (
        Key::IndicatorMemoryFull,
        "RAM: {in_use}, fast alles; das System kann langsam werden. Schließen Sie andere \
         Apps.",
    ),
    (
        Key::IndicatorMemoryBoth,
        "RAM: Open Record nutzt {value}; {in_use}.",
    ),
    (Key::IndicatorMemoryOwn, "RAM: Open Record nutzt {value}."),
    (Key::IndicatorMemorySystem, "RAM: {in_use}."),
    (Key::IndicatorMemoryUnmeasured, "RAM: nicht gemessen."),
    (
        Key::IndicatorVramUses,
        "Videospeicher: Open Record nutzt {value}.",
    ),
    (
        Key::IndicatorVramUnmeasured,
        "Videospeicher: nicht gemessen.",
    ),
    (Key::IndicatorEncoder, "Encoder: zu {value} ausgelastet."),
    (
        Key::IndicatorEncoderHigh,
        "Encoder: zu {value} ausgelastet; Frames können verloren gehen. Senken Sie die \
         Auflösung, die Bildrate oder das Preset des Encoders.",
    ),
    (Key::IndicatorNoFrame, "kein Frame"),
    (Key::IndicatorOneFrame, "{count}\u{a0}Frame"),
    (Key::IndicatorFrames, "{count}\u{a0}Frames"),
    (
        Key::IndicatorDropped,
        "Verloren: {counted} seit dem Start der Ausgaben{share}.",
    ),
    (
        Key::IndicatorDroppedRising,
        "Verloren: {counted} seit dem Start der Ausgaben{share}, und es werden mehr. \
         Schließen Sie andere Apps oder senken Sie die Ausgabeeinstellungen.",
    ),
    (
        Key::IndicatorDroppedMany,
        "Verloren: {counted} seit dem Start der Ausgaben{share}, viele gerade eben. \
         Schließen Sie andere Apps oder senken Sie die Ausgabeeinstellungen.",
    ),
    (
        Key::IndicatorDiskAmple,
        "Datenträger: {value} frei, wo die Aufnahme gespeichert wird.",
    ),
    (
        Key::IndicatorDiskLow,
        "Datenträger: nur {value} frei, wo die Aufnahme gespeichert wird; sie endet, bevor \
         er voll ist.",
    ),
    (
        Key::IndicatorDiskCritical,
        "Datenträger: {value} frei, unter der Stopp-Schwelle; die Aufnahme endet und \
         behält ihre Datei.",
    ),
];
