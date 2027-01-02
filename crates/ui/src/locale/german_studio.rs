//! The German texts of `english_studio.rs`.

use super::Key;

/// The keys of the transition settings with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioSettingsOne, "Übergang: {transition}"),
    (Key::StudioSettingsEach, "Übergang: einer pro Leinwand"),
    (Key::StudioSettings, "Einstellungen des Übergangs"),
    (Key::StudioSettingsFor, "Leinwände, für die das gilt"),
    (Key::StudioSettingsLine, "{canvas}: {transition}"),
    (Key::StudioKind, "Art des Übergangs"),
    (Key::StudioKindCut, "Schnitt"),
    (Key::StudioKindFade, "Blende"),
    (Key::StudioKindWipe, "Wischen"),
    (Key::StudioKindStinger, "Stinger"),
    (Key::StudioTimed, "{kind}, {ms}\u{a0}ms"),
    (Key::StudioWiped, "{kind}, {ms}\u{a0}ms · {direction}"),
    (Key::StudioDirection, "Wischrichtung"),
    (Key::StudioWipeLeft, "Nach links"),
    (Key::StudioWipeRight, "Nach rechts"),
    (Key::StudioWipeUp, "Nach oben"),
    (Key::StudioWipeDown, "Nach unten"),
    (Key::StudioDuration, "Dauer in Millisekunden"),
    (Key::StudioRange, "Von {min} bis {max}."),
    (
        Key::StudioNotInRange,
        "Geben Sie eine ganze Zahl von {min} bis {max} ein.",
    ),
    (Key::StudioStingerChoose, "Ordner wählen…"),
    (
        Key::StudioStingerNone,
        "Wählen Sie den Ordner des Stingers: Bilder mit Transparenz, eines pro Frame, in \
         der Reihenfolge ihrer Namen. Bis dahin bleibt der Übergang, wie er war.",
    ),
    (Key::StudioStingerFolder, "Ordner: {folder}"),
    (Key::StudioStingerReading, "Bilder werden gelesen…"),
    (Key::StudioStingerRate, "Bilder pro Sekunde"),
    (Key::StudioStingerCut, "Schnittpunkt in Millisekunden"),
    (
        Key::StudioStingerCutHelp,
        "Wann die neue Szene die alte ersetzt, bis {max}.",
    ),
    (
        Key::StudioStingerRefused,
        "Der Stinger wurde nicht genutzt: {reason}",
    ),
    (
        Key::StudioStingerLength,
        "Die Bilder müssen bei dieser Bildrate {min} bis {max}\u{a0}Millisekunden dauern. \
         Der Übergang bleibt, wie er war.",
    ),
    (
        Key::StudioStingerNotReady,
        "Der Stinger läuft als Schnitt: {reason}",
    ),
    (
        Key::ServiceTheStingerFramesCannotBePlayed,
        "Die Bilder des Stingers lassen sich mit dieser Bildrate und diesem Schnittpunkt \
         nicht abspielen.",
    ),
    (
        Key::ServiceStingerFrameOfFailed,
        "Stinger-Bild {number} von {total}: {error}",
    ),
    (
        Key::ServiceAStingerLastsBetween,
        "ein Stinger dauert {min} bis {max}\u{a0}Millisekunden",
    ),
    (
        Key::ServiceAStingerCutPointIsWithin,
        "der Schnittpunkt eines Stingers liegt innerhalb seiner Länge",
    ),
    (Key::StudioProgramMobile, "Programm, Mobil-Leinwand"),
    (Key::StudioPreviewSwitch, "Vorschau der Leinwand {canvas}"),
    (Key::StudioPreviewOff, "Vorschau aus"),
];
