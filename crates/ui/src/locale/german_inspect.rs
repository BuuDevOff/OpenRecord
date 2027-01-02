//! The German texts of `english_inspect.rs`.

use super::Key;

/// The keys of the source inspector's panel with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectCloseName, "Inspektor schließen"),
    (Key::InspectClose, "Schließen"),
    (
        Key::InspectInstances,
        "Diese Quelle wird an {count} {count:Stelle|Stellen} genutzt. Was Sie hier \
         einstellen, gilt nur für diese.",
    ),
    (Key::InspectItemOpacity, "Deckkraft des Elements"),
    (Key::InspectBlend, "Mischmodus"),
    (Key::InspectBlendName, "Mischmodus {mode}"),
    (Key::InspectFilterOn, "{filter} {number} an"),
    (Key::InspectUp, "Hoch"),
    (Key::InspectDown, "Runter"),
    (Key::InspectRemove, "Entfernen"),
    (Key::InspectUpName, "{filter} {number} nach oben"),
    (Key::InspectDownName, "{filter} {number} nach unten"),
    (Key::InspectRemoveName, "{filter} {number} entfernen"),
    (Key::InspectKeyColor, "Key-Farbe"),
    (Key::InspectKeyColorName, "Key-Farbe {name}"),
    (Key::InspectChooseName, "Maskenbild wählen"),
    (Key::InspectChoose, "Auswählen…"),
    (Key::InspectNoImage, "Kein Bild: Nichts ist maskiert."),
    (Key::InspectClearName, "Maskenbild entfernen"),
    (Key::InspectClear, "Löschen"),
    (Key::InspectMaskChannel, "Maskenkanal"),
    (Key::InspectChannel, "Kanal"),
    (Key::InspectAlpha, "Alpha"),
    (Key::InspectLuma, "Luminanz"),
    (Key::InspectMaskChannelName, "Maskenkanal {name}"),
    (Key::InspectInvertName, "Maske umkehren"),
    (Key::InspectInvert, "Umkehren"),
    (Key::InspectTitle, "Effekte von {name}"),
    (
        Key::InspectFilters,
        "Filter in der Reihenfolge ihrer Wirkung",
    ),
    (Key::InspectNoFilter, "Noch kein Filter."),
    (
        Key::InspectNoSource,
        "Nur ein Element, das eine Quelle zeigt, hat Deckkraft, Mischmodus oder Filter.",
    ),
    (
        Key::InspectNotApplied,
        "Die Änderung wurde nicht angewendet: {error}.",
    ),
    (Key::InspectMagenta, "Magenta"),
    (Key::InspectReconnectName, "Quelle neu verbinden"),
];
