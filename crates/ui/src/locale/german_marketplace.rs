//! The German texts of `english_marketplace.rs`.

use super::Key;

/// The keys of the registry's list with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Plugins des Verzeichnisses"),
    (Key::MarketplaceSearch, "Plugins suchen"),
    (Key::MarketplaceCategory, "Kategorie"),
    (Key::MarketplaceAll, "Alle"),
    (Key::MarketplaceRead, "Liste laden"),
    (Key::MarketplaceRefresh, "Liste aktualisieren"),
    (
        Key::MarketplaceReading,
        "Liste des Verzeichnisses wird geladen…",
    ),
    (
        Key::MarketplaceNeverRead,
        "Die Liste wurde noch nicht geladen. Open Record verbindet sich nur mit dem \
         Verzeichnis, wenn Sie auf die Schaltfläche klicken.",
    ),
    (
        Key::MarketplaceExpired,
        "Diese Liste ist veraltet. Aktualisieren Sie sie, bevor Sie daraus ein Plugin \
         installieren.",
    ),
    (
        Key::MarketplaceEmpty,
        "Das Verzeichnis enthält kein Plugin.",
    ),
    (
        Key::MarketplaceNothingFound,
        "Kein Plugin passt zu dieser Suche und Kategorie.",
    ),
    (
        Key::MarketplaceMore,
        "{count} weitere {count:Plugin passt|Plugins passen}. Grenzen Sie die Suche ein, \
         um mehr zu sehen.",
    ),
    (Key::MarketplaceAsks, "Berechtigungen: {list}"),
    (Key::MarketplaceAskStorage, "Eigene Daten aufbewahren"),
    (
        Key::MarketplaceAskUnknown,
        "{word} (dieser Version nicht bekannt)",
    ),
    (Key::MarketplaceAdded, "Von Ihnen hinzugefügt"),
    (
        Key::MarketplaceAddedBody,
        "Diese Plugins haben Sie mit dem Befehl „or plugin add“ hinzugefügt. Das \
         Verzeichnis hat sie nicht geprüft. Um eines aus dieser Liste zu nehmen, nutzen \
         Sie „or plugin delete“.",
    ),
    (
        Key::MarketplaceAddedFailed,
        "Das Paket von {name} war dort, von wo Sie es hinzugefügt haben, nicht lesbar oder \
         ist nicht mehr dieselbe Datei. Fügen Sie es mit „or plugin add“ erneut hinzu.",
    ),
    (Key::MarketplaceInstall, "Installieren…"),
    (Key::MarketplaceInstallName, "{name} {version} installieren"),
    (Key::MarketplaceUpdate, "Auf {version} aktualisieren…"),
    (
        Key::MarketplaceUpdateName,
        "{name} von {from} auf {version} aktualisieren",
    ),
    (Key::MarketplaceInstalled, "Installiert"),
    (Key::MarketplaceDownloading, "{name} wird heruntergeladen…"),
    (
        Key::MarketplaceWhyOffline,
        "Das Verzeichnis ist nicht erreichbar. Prüfen Sie Ihre Verbindung und versuchen \
         Sie es erneut.",
    ),
    (
        Key::MarketplaceWhyNotSetUp,
        "Die Liste muss geladen werden, bevor sich daraus ein Plugin installieren lässt.",
    ),
    (
        Key::MarketplaceWhyUntrusted,
        "Die Liste des Verzeichnisses ist nicht mit dem Schlüssel signiert, dem Open \
         Record dafür vertraut, und wurde daher abgelehnt.",
    ),
    (
        Key::MarketplaceWhyUnreadable,
        "Die Antwort des Verzeichnisses ist nicht lesbar. Es wurde nichts geändert.",
    ),
    (
        Key::MarketplaceWhyNewer,
        "Die Liste des Verzeichnisses braucht eine neuere Version von Open Record.",
    ),
    (
        Key::MarketplaceWhyOutOfDate,
        "Die Liste des Verzeichnisses ist veraltet und wurde daher abgelehnt.",
    ),
    (
        Key::MarketplaceWhyNotOffered,
        "Das Verzeichnis bietet diese Version nicht mehr an. Aktualisieren Sie die Liste.",
    ),
    (
        Key::MarketplaceWhyStorage,
        "Die Dateien des Verzeichnisses konnten nicht auf diesem Computer gespeichert \
         werden.",
    ),
    (Key::MarketplaceManage, "Auf diesem Computer"),
    (
        Key::MarketplaceManageBody,
        "Einstellungen > Plugins zeigt die installierten Plugins und was jedes darf, \
         aktualisiert sie, setzt sie zurück, deinstalliert sie und installiert ein Plugin, \
         das Sie als Dateien haben. Um dieser Seite ein Plugin von GitHub oder aus einem \
         Ordner hinzuzufügen, nutzen Sie den Befehl „or plugin add“ in einem Terminal.",
    ),
    (Key::MarketplaceDiscover, "Entdecken"),
    (Key::MarketplaceMine, "Meine Plugins"),
    (Key::MarketplaceTrending, "Im Trend"),
    (Key::MarketplaceFresh, "Neu"),
    (Key::MarketplaceUpdated, "Kürzlich aktualisiert"),
    (Key::MarketplaceFeatured, "Empfohlen"),
    (Key::MarketplaceAllPlugins, "Alle Plugins"),
    (Key::MarketplaceResults, "Ergebnisse"),
    (Key::MarketplaceDetails, "Details"),
    (Key::MarketplaceDetailsName, "Details zu {name}"),
    (Key::MarketplaceBack, "Zurück"),
    (Key::MarketplaceDownloads, "{count} Downloads"),
    (Key::MarketplaceDownloadOne, "1 Download"),
    (Key::MarketplaceVersion, "Version {version}"),
    (Key::MarketplacePermissions, "Berechtigungen"),
    (Key::MarketplacePictures, "Bilder"),
    (Key::MarketplaceBefore, "Vorherige in {row}"),
    (Key::MarketplaceAfter, "Nächste in {row}"),
    (
        Key::MarketplaceStart,
        "Plugins für Ihre Szenen und Streams finden",
    ),
    (
        Key::MarketplaceNoneMine,
        "Auf diesem Computer ist noch kein Plugin installiert.",
    ),
    (
        Key::MarketplaceUnchecked,
        "Das Verzeichnis hat dieses Plugin nicht geprüft.",
    ),
];
