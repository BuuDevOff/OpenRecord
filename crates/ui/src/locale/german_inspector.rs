//! The German texts of `english_inspector.rs`.

use super::Key;

/// The keys of the source inspector with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectorColorCorrection, "Farbkorrektur"),
    (Key::InspectorChroma, "Chroma-Key"),
    (Key::InspectorImageMask, "Bildmaske"),
    (Key::InspectorAddColorCorrection, "Farbkorrektur hinzufügen"),
    (Key::InspectorAddChroma, "Chroma-Key hinzufügen"),
    (Key::InspectorAddImageMask, "Bildmaske hinzufügen"),
    (Key::InspectorBlendNormal, "Normal"),
    (Key::InspectorBlendAdd, "Addieren"),
    (Key::InspectorBlendMultiply, "Multiplizieren"),
    (Key::InspectorBlendScreen, "Negativ"),
    (Key::InspectorBrightness, "Helligkeit"),
    (Key::InspectorContrast, "Kontrast"),
    (Key::InspectorSaturation, "Sättigung"),
    (Key::InspectorGamma, "Gamma"),
    (Key::InspectorHueShift, "Farbton"),
    (Key::InspectorOpacity, "Deckkraft"),
    (Key::InspectorSimilarity, "Ähnlichkeit"),
    (Key::InspectorSmoothness, "Glättung"),
    (Key::InspectorSpill, "Farbsaum-Reduktion"),
    (Key::InspectorKeyRed, "Key Rot"),
    (Key::InspectorKeyGreen, "Key Grün"),
    (Key::InspectorKeyBlue, "Key Blau"),
    (Key::InspectorSource, "Quelle"),
    (Key::InspectorScene, "Szene"),
    (Key::InspectorKnobName, "{filter} {knob}"),
    (Key::InspectorFilterName, "{filter} {place} von {count}"),
    (
        Key::InspectorFilterNameOff,
        "{filter} {place} von {count}, aus",
    ),
    (Key::InspectPluginFilters, "Filter aus Plugins"),
    (Key::InspectPluginAdd, "{name} hinzufügen"),
    (
        Key::InspectPluginRunning,
        "Kommt aus einem Plugin. Wirkt vor den eigenen Filtern von Open Record.",
    ),
    (
        Key::InspectPluginStarting,
        "Das Plugin startet. Bis dahin wird die Quelle ohne diesen Filter gezeigt.",
    ),
    (
        Key::InspectPluginOff,
        "Das Plugin ist aus, daher wird die Quelle ohne diesen Filter gezeigt. Schalten \
         Sie es unter Einstellungen > Plugins ein.",
    ),
    (
        Key::InspectPluginStopped,
        "Das Plugin wurde unerwartet beendet, daher wird die Quelle ohne diesen Filter \
         gezeigt. Unter Einstellungen > Plugins steht, ob es neu startet.",
    ),
    (
        Key::InspectPluginMissing,
        "Das Plugin ist nicht installiert, daher wird die Quelle ohne diesen Filter \
         gezeigt.",
    ),
    (
        Key::InspectPluginLate,
        "Das Plugin braucht zu lange, daher wird die Quelle ohne diesen Filter gezeigt, \
         bis es antwortet.",
    ),
    (
        Key::InspectPluginUnreadable,
        "Das Bild dieser Quelle bleibt auf der Grafikkarte, wo Plugins es nicht filtern \
         können, daher wird sie ohne diesen Filter gezeigt.",
    ),
    (
        Key::InspectPluginLateCount,
        "So oft wurde eine Quelle seit dem Start von Open Record ohne ihn gezeigt, weil \
         das Plugin zu lange brauchte: {count}.",
    ),
];
