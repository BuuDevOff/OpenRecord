//! The German texts of `english_import_report.rs`.

use super::Key;

/// The keys of the report with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ImportReportTitle, "Importbericht"),
    (
        Key::ImportReportIntro,
        "Was aus jedem Teil der Datei geworden ist. Open Record hat die Datei nur gelesen \
         und nicht geändert.",
    ),
    (Key::ImportReportClose, "Importbericht schließen"),
    (Key::ImportReportShow, "Nach Status anzeigen"),
    (Key::ImportReportAgain, "Letzten Importbericht anzeigen"),
    (Key::ImportReportCount, "{state} ({count})"),
    (Key::ImportReportAll, "Alle"),
    (Key::ImportReportCompatible, "Kompatibel"),
    (Key::ImportReportConverted, "Umgewandelt"),
    (Key::ImportReportPartly, "Teilweise übernommen"),
    (Key::ImportReportPluginNeeded, "Plugin nötig"),
    (Key::ImportReportNotSupported, "Nicht unterstützt"),
    (Key::ImportReportNone, "Nichts hat diesen Status."),
    (Key::ImportReportMore, "{count} weitere anzeigen"),
    (Key::ImportReportScene, "Szene"),
    (Key::ImportReportGroup, "Gruppe"),
    (Key::ImportReportSource, "Quelle"),
    (Key::ImportReportFilter, "Filter"),
    (Key::ImportReportFilterOf, "Filter von {name}"),
    (Key::ImportReportShortcuts, "Tastenkürzel"),
    (Key::ImportReportTransition, "Übergang"),
    (Key::ImportReportScript, "Skript"),
    (Key::ImportReportRow, "{name}. {thing}. {state}. {why}"),
    (
        Key::ImportReportOffered,
        "Das Plugin {plugin} ist dafür gemacht. Fügen Sie es nach der Installation selbst \
         zu Ihren Szenen hinzu.",
    ),
    (Key::ImportReportOpen, "Im Marketplace ansehen"),
    (
        Key::ImportReportOpenName,
        "{plugin} im Marketplace ansehen, für {name}",
    ),
    (
        Key::ImportReportNotYet,
        "Open Record hat noch nichts Entsprechendes.",
    ),
    (
        Key::ImportReportNothing,
        "Open Record hat nichts dieser Art.",
    ),
    (
        Key::ImportWhyTarget,
        "Was sie aufnimmt, wurde hier nicht gefunden. Wählen Sie es neu.",
    ),
    (
        Key::ImportWhyContent,
        "Datei, Adresse oder Text war nicht nutzbar. Legen Sie das neu fest.",
    ),
    (
        Key::ImportWhySound,
        "Töne werden im Audiomixer eingestellt. Fügen Sie diesen dort hinzu.",
    ),
    (
        Key::ImportWhySoundEffect,
        "Toneffekte werden im Audiomixer eingestellt. Fügen Sie diesen dort hinzu.",
    ),
    (
        Key::ImportWhyVolume,
        "Lautstärke, Balance, Tonverzögerung, Mithören oder Stummschaltung wurde nicht \
         übernommen. Stellen Sie das im Audiomixer ein.",
    ),
    (
        Key::ImportWhyUnused,
        "Keine übernommene Szene zeigt sie, daher wurde sie ausgelassen.",
    ),
    (
        Key::ImportWhyMissing,
        "Eine Szene zeigt sie, aber die Datei enthält sie nicht.",
    ),
    (
        Key::ImportWhyOwnerLeftOut,
        "Das, worauf er lag, wurde ausgelassen.",
    ),
    (
        Key::ImportWhyNotOnSource,
        "Er lag auf einer Szene oder einer Gruppe. Hier gibt es Filter nur auf Quellen.",
    ),
    (
        Key::ImportWhyBlend,
        "Der Mischmodus wurde nicht übernommen.",
    ),
    (
        Key::ImportWhyScaling,
        "Der Skalierungsfilter wurde nicht genau so übernommen.",
    ),
    (
        Key::ImportWhyBounds,
        "Kann jetzt größer als die eigene Größe gezeichnet werden.",
    ),
    (
        Key::ImportWhyGroupBox,
        "Zuschnitt oder Rahmen der Gruppe wurde nicht übernommen.",
    ),
    (
        Key::ImportWhyItemTransition,
        "Der Übergang beim Ein- oder Ausblenden wurde nicht übernommen.",
    ),
    (
        Key::ImportWhyNested,
        "Die gezeigten Szenen wurden entfernt: Sie bildeten eine Schleife oder gingen zu \
         tief.",
    ),
    (
        Key::ImportWhyFolders,
        "Die Ordner wurden nicht übernommen, ihr Inhalt schon.",
    ),
    (
        Key::ImportWhyTooMany,
        "Die Datei enthält mehr, als Open Record an einer Stelle behalten kann.",
    ),
    (
        Key::ImportWhyFont,
        "Die Schriftart wurde nicht übernommen. Open Record zeichnet Texte mit einer \
         eigenen.",
    ),
    (
        Key::ImportWhyCropOff,
        "Dieser Zuschnitt war ausgeschaltet und wurde daher ausgelassen.",
    ),
    (
        Key::ImportWhyCropBySize,
        "Dieser Zuschnitt nennt Größe und Position. Nur Zuschnitte von den Kanten her \
         werden übernommen.",
    ),
    (
        Key::ImportWhyMaskKind,
        "Diese Maske addiert oder multipliziert ein Bild. Nur Masken, die verdecken, \
         werden übernommen.",
    ),
    (
        Key::ImportWhyStrength,
        "Die Werte wurden übernommen, das Bild kann aber etwas abweichen.",
    ),
    (
        Key::ImportWhySettings,
        "Diese Einstellungen wurden nicht gelesen: {names}.",
    ),
    (
        Key::ImportWhyNeverBrought,
        "Open Record importiert das nicht. Stellen Sie es hier neu ein.",
    ),
];
