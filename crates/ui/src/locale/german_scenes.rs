//! The German texts of `english_scenes.rs`.

use super::Key;

/// The keys of the scenes rail with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::CollectionBusy,
        "Warten Sie, bis die letzte Änderung fertig ist",
    ),
    (
        Key::CollectionNameTaken,
        "Eine andere Sammlung hat diesen Namen.",
    ),
    (
        Key::CollectionDeleteOpen,
        "Öffnen Sie eine andere Sammlung, bevor Sie diese entfernen.",
    ),
    (
        Key::CollectionUnknown,
        "Diese Sammlung gibt es nicht mehr. Die Liste ist jetzt aktuell.",
    ),
    (
        Key::CollectionNotChanged,
        "Die Sammlungen konnten nicht geändert werden: {reason}.",
    ),
    (Key::CollectionSection, "Sammlungen"),
    (
        Key::CollectionListingOthers,
        "{name} (weitere werden gelesen…)",
    ),
    (Key::CollectionOpenHint, "Offen"),
    (Key::CollectionNew, "Neue Sammlung"),
    (Key::CollectionDuplicate, "Sammlung duplizieren"),
    (Key::CollectionRename, "Sammlung umbenennen…"),
    (Key::CollectionListing, "Sammlungen werden gelesen"),
    (
        Key::CollectionAddAnother,
        "Fügen Sie zuerst eine andere Sammlung hinzu",
    ),
    (Key::CollectionRemove, "Sammlung entfernen…"),
    (Key::CollectionImport, "Sammlung importieren…"),
    (Key::CollectionExport, "Sammlung exportieren…"),
    (Key::CollectionUnreadable, "Lässt sich nicht öffnen"),
    (
        Key::CollectionRemoveUnreadable,
        "Unlesbare Sammlung {number} entfernen…",
    ),
    (
        Key::CollectionRemoveUnreadableQuestion,
        "Diese Sammlung entfernen? Sie lässt sich nicht öffnen und verschwindet aus der \
         Liste. Die Datei wird beiseitegelegt.",
    ),
    (
        Key::CollectionRemoveOpenQuestionOne,
        "Sammlung „{name}“ und ihre 1 Szene entfernen? Stattdessen öffnet sich „{next}“. \
         Die Datei wird beiseitegelegt.",
    ),
    (
        Key::CollectionRemoveOpenQuestionMany,
        "Sammlung „{name}“ und ihre {count} Szenen entfernen? Stattdessen öffnet sich \
         „{next}“. Die Datei wird beiseitegelegt.",
    ),
    (
        Key::CollectionRemoveQuestion,
        "Sammlung „{name}“ entfernen? Die Datei wird beiseitegelegt.",
    ),
    (
        Key::CollectionNotListed,
        "Die Sammlungen konnten nicht aufgelistet werden: {reason}.",
    ),
    (Key::CollectionNoScenes, "Keine Szenen zum Exportieren"),
    (
        Key::CollectionNotOpened,
        "Sammlung nicht geöffnet. {reason}",
    ),
    (
        Key::CollectionMadeNotOpened,
        "Sammlung erstellt, aber nicht geöffnet. {reason}",
    ),
    (
        Key::CollectionCopyNotOpened,
        "Kopie erstellt, aber nicht geöffnet. {reason}",
    ),
    (
        Key::CollectionNotRemoved,
        "Sammlung nicht entfernt. {reason}",
    ),
    (Key::CollectionImportPrompt, "Importieren"),
    (
        Key::CollectionImportNoDialog,
        "Die Sammlung konnte nicht importiert werden: Das Auswahlfenster ging nicht auf.",
    ),
    (
        Key::CollectionImportFailed,
        "Die Sammlung konnte nicht importiert werden: {reason}.",
    ),
    (
        Key::CollectionNotImported,
        "Sammlung nicht importiert. {reason}",
    ),
    (
        Key::CollectionImportedNotOpened,
        "Sammlung importiert, aber nicht geöffnet. {reason}",
    ),
    (
        Key::CollectionNameNotChanged,
        "Name nicht geändert. {reason}",
    ),
    (Key::CollectionButtonName, "Szenensammlung: {name}"),
    (
        Key::ScenesImportNoDialog,
        "Die Szenen konnten nicht importiert werden: Das Auswahlfenster ging nicht auf.",
    ),
    (
        Key::ScenesExportNoDialog,
        "Die Szenen konnten nicht exportiert werden: Das Auswahlfenster ging nicht auf.",
    ),
    (
        Key::ScenesImportFailed,
        "Die Szenen konnten nicht importiert werden: {reason}.",
    ),
    (
        Key::ScenesExportFailed,
        "Die Szenen konnten nicht exportiert werden: {reason}.",
    ),
    (Key::ScenesImportedOne, "1 Szene importiert."),
    (Key::ScenesImportedMany, "{count} Szenen importiert."),
    (Key::ScenesExported, "Nach {file} exportiert."),
    (
        Key::ScenesFilesMissing,
        "Einige Dateien sind nicht auf diesem Computer. Wählen Sie sie im Menü jeder \
         Quelle neu: {names}.",
    ),
    (
        Key::ScenesFilesMissingMore,
        "Einige Dateien sind nicht auf diesem Computer. Wählen Sie sie im Menü jeder \
         Quelle neu: {names} und {count} weitere.",
    ),
    (
        Key::ScenesImportTarget,
        "Hier nicht gefunden, wählen Sie, was sie aufnehmen: {names}.",
    ),
    (
        Key::ScenesImportContent,
        "Legen Sie Datei, Adresse oder Text neu fest: {names}.",
    ),
    (
        Key::ScenesImportSound,
        "Töne werden im Audiomixer eingestellt, daher ausgelassen: {names}.",
    ),
    (
        Key::ScenesImportUnknown,
        "Open Record hat keine solche Quelle, daher ausgelassen: {names}.",
    ),
    (
        Key::ScenesImportFilters,
        "Einige ihrer Filter wurden ausgelassen: {names}.",
    ),
    (
        Key::ScenesImportLook,
        "Diese können anders aussehen: {names}.",
    ),
    (Key::ScenesImportMore, "{names} und {count} weitere"),
    (Key::SourceKindDisplay, "Bildschirm"),
    (Key::SourceKindWindow, "Fenster"),
    (Key::SourceFullScreenGame, "Spiel im Vollbild"),
    (Key::SourceKindVideoDevice, "Videogerät"),
    (Key::SourceKindImage, "Bild"),
    (Key::SourceKindColor, "Farbe"),
    (Key::SourceKindText, "Text"),
    (Key::SourceKindSlideshow, "Diashow"),
    (Key::SourceKindVideoFile, "Videodatei"),
    (Key::SourceKindMediaPlaylist, "Medien-Playlist"),
    (Key::SourceKindAudioFile, "Audiodatei"),
    (Key::SourceKindPlugin, "Plugin"),
    (Key::PluginSourceLoading, "Suche nach Plugins…"),
    (
        Key::PluginSourceNone,
        "Kein installiertes Plugin liefert ein Bild. Installieren Sie eines unter \
         Einstellungen > Plugins.",
    ),
    (
        Key::PluginSourceMissing,
        "Das gewählte Plugin ist nicht installiert.",
    ),
    (
        Key::PluginSourceUnreadable,
        "Die installierten Plugins konnten nicht gelesen werden.",
    ),
    (Key::PluginSettingNoPicture, "Dieses Bild entfernen"),
    (
        Key::PluginPictureNotFound,
        "Dieses Bild fehlt oder ist nicht lesbar.",
    ),
    (
        Key::PluginPictureNotOne,
        "Diese Datei ist kein Bild in PNG, JPEG, WebP, GIF oder BMP.",
    ),
    (
        Key::PluginPictureTooLarge,
        "Dieses Bild ist zu groß: höchstens 16\u{a0}MB.",
    ),
    (Key::PluginSourceNotChosen, "Wählen Sie ein Plugin."),
    (
        Key::PluginSourceNotInThisBuild,
        "In dieser Version gibt es keine Plugins.",
    ),
    (
        Key::PluginSourceNotRunning,
        "Dieses Plugin läuft nicht. Schalten Sie es unter Einstellungen > Plugins ein.",
    ),
    (
        Key::PluginSourceTextNotDrawn,
        "Der Text des Plugins konnte nicht gezeichnet werden.",
    ),
    (Key::ScenesMissing, "Fehlt"),
    (Key::ScenesGroup, "Gruppe"),
    (Key::ScenesNestedScene, "Szene in Szene"),
    (Key::ScenesGroupEmpty, "Gruppe · leer"),
    (Key::ScenesGroupOne, "Gruppe · {count}\u{a0}Element"),
    (Key::ScenesGroupMany, "Gruppe · {count}\u{a0}Elemente"),
    (Key::ScenesNotChosen, "nicht gewählt"),
    (Key::ScenesTextEmpty, "leer"),
    (Key::ScenesContainsThis, "Enthält diese Szene"),
    (Key::ScenesTooDeep, "Zu tief verschachtelt"),
    (Key::ScenesCannotPlace, "Geht hier nicht"),
    (
        Key::ScenesRemoveScene,
        "„{name}“ entfernen? Sie können das rückgängig machen.",
    ),
    (
        Key::ScenesRemoveSceneHostedOne,
        "„{name}“ entfernen? Verschwindet auch aus {count} anderen Szene. Sie können das \
         rückgängig machen.",
    ),
    (
        Key::ScenesRemoveSceneHostedMany,
        "„{name}“ entfernen? Verschwindet auch aus {count} anderen Szenen. Sie können das \
         rückgängig machen.",
    ),
    (
        Key::ScenesRemoveItem,
        "„{name}“ entfernen? Nirgends sonst genutzte Quellen verschwinden mit. Sie können \
         das rückgängig machen.",
    ),
    (
        Key::ScenesRemoveInstanceOne,
        "„{name}“ entfernen? Die Quelle bleibt an {count} anderen Stelle. Sie können das \
         rückgängig machen.",
    ),
    (
        Key::ScenesRemoveInstanceMany,
        "„{name}“ entfernen? Die Quelle bleibt an {count} anderen Stellen. Sie können das \
         rückgängig machen.",
    ),
    (
        Key::ScenesRemoveGroupOne,
        "„{name}“ und das Element darin entfernen? Nirgends sonst genutzte Quellen \
         verschwinden mit. Sie können das rückgängig machen.",
    ),
    (
        Key::ScenesRemoveGroupMany,
        "„{name}“ und die {inside} Elemente darin entfernen? Nirgends sonst genutzte \
         Quellen verschwinden mit. Sie können das rückgängig machen.",
    ),
    (
        Key::ScenesRemoveItems,
        "{count} {count:Element|Elemente} entfernen? Nirgends sonst genutzte Quellen \
         verschwinden mit. Sie können das rückgängig machen.",
    ),
    (
        Key::ScenesRemoveItemsGroupedOne,
        "{count} {count:Element|Elemente} und {inside} gruppiertes Element entfernen? \
         Nirgends sonst genutzte Quellen verschwinden mit. Sie können das rückgängig \
         machen.",
    ),
    (
        Key::ScenesRemoveItemsGroupedMany,
        "{count} {count:Element|Elemente} und {inside} gruppierte Elemente entfernen? \
         Nirgends sonst genutzte Quellen verschwinden mit. Sie können das rückgängig \
         machen.",
    ),
    (Key::ScenesNameTaken, "Eine andere Szene hat diesen Namen."),
    (Key::ScenesNameEmpty, "Namen eingeben."),
    (Key::ScenesNameTooLong, "Höchstens {max}\u{a0}Zeichen."),
    (Key::ScenesNameControl, "Entfernen Sie die Steuerzeichen."),
    (
        Key::ScenesCycle,
        "Eine Szene kann sich nicht selbst enthalten.",
    ),
    (
        Key::ScenesNestTooDeep,
        "Szenen lassen sich höchstens {max}\u{a0}Ebenen tief verschachteln.",
    ),
    (Key::ScenesGroupInGroup, "Gruppen passen nicht in Gruppen."),
    (
        Key::ScenesGroupNotUniform,
        "In eine ungleichmäßig gestreckte Gruppe lässt sich nichts hinein- oder \
         herausschieben.",
    ),
    (Key::ScenesLocked, "Das Element ist gesperrt."),
    (Key::DeviceLooking, "Suche nach Kameras und Capture-Karten…"),
    (
        Key::DeviceNoneFound,
        "Keine Kamera oder Capture-Karte gefunden.",
    ),
    (
        Key::DeviceChosenMissing,
        "Das gewählte Gerät ist nicht angeschlossen.",
    ),
    (
        Key::DeviceUnsupported,
        "Kameras und Capture-Karten werden auf diesem System noch nicht unterstützt.",
    ),
    (
        Key::DeviceNotConnected,
        "Das Gerät ist nicht angeschlossen.",
    ),
    (
        Key::DeviceAccessDenied,
        "Der Kamerazugriff ist in den Datenschutzeinstellungen des Systems ausgeschaltet.",
    ),
    (Key::DeviceBusy, "Eine andere Anwendung nutzt das Gerät."),
    (Key::DeviceUnreadable, "Das Gerät war nicht lesbar."),
    (Key::DeviceFormat, "Format"),
    (
        Key::DeviceReadingFormats,
        "Formate des Geräts werden gelesen…",
    ),
    (Key::DeviceAutomatic, "Automatisch"),
    (
        Key::DeviceMoreNotListed,
        "{count}\u{a0}weitere nicht aufgelistet.",
    ),
    (
        Key::DeviceClosestFormat,
        "Das gewählte Format wird nicht angeboten: Das ähnlichste wird genutzt.",
    ),
    (Key::DeviceRunsIn, "Läuft in {mode}, {format}."),
    (Key::DeviceReadFormats, "Formate neu lesen"),
    (Key::DeviceOtherFormat, "Anderes Format"),
    (
        Key::DeviceOtherFormatSentence,
        "Open Record nutzt dieses Gerät schon in {mode}. Diese Quelle zeigt so lange \
         dieses Bild.",
    ),
    (Key::SlideshowNoImage, "Kein Bild gewählt."),
    (Key::SlideshowOneImage, "{count}\u{a0}Bild"),
    (Key::SlideshowImages, "{count}\u{a0}Bilder"),
    (Key::PlaylistOneVideo, "{count}\u{a0}Video"),
    (Key::PlaylistVideos, "{count}\u{a0}Videos"),
    (Key::SlideshowAFolder, "Ein Ordner"),
    (Key::SlideshowFolder, "Ordner: {name}"),
    (Key::SlideshowChooseImages, "Bilder wählen…"),
    (Key::SlideshowChooseFolder, "Ordner wählen…"),
    (Key::SlideshowDuration, "Dauer"),
    (Key::SlideshowOther, "Andere"),
    (Key::SlideshowTransition, "Übergang"),
    (Key::SlideshowCut, "Schnitt"),
    (Key::SlideshowFade, "Blende"),
    (Key::SlideshowAtTheEnd, "Am Ende"),
    (Key::SlideshowLoop, "Schleife"),
    (Key::SlideshowStop, "Anhalten"),
    (Key::SlideshowShuffle, "Zufällig"),
    (Key::SlideshowOn, "Ein"),
    (Key::SlideshowOff, "Aus"),
    (
        Key::SlideshowTooMany,
        "Eine Diashow zeigt höchstens {max} Bilder: Wählen Sie weniger oder ihren Ordner.",
    ),
    (
        Key::SlideshowBadPath,
        "Der Pfad dieser Datei ist nicht nutzbar.",
    ),
    (Key::SlideshowChoosePrompt, "Auswählen"),
    (
        Key::SlideshowNoDialog,
        "Das Auswahlfenster des Systems ging nicht auf.",
    ),
    (Key::MediaAddVideosFirst, "Zuerst Videos hinzufügen"),
    (Key::MediaAddVideos, "Videos hinzufügen…"),
    (Key::MediaAddPrompt, "Hinzufügen"),
    (Key::MediaPlay, "Abspielen"),
    (Key::MediaPause, "Pause"),
    (Key::MediaPlaying, "Läuft"),
    (Key::MediaPaused, "Pausiert"),
    (Key::MediaPrevious, "Zurück"),
    (Key::MediaNext, "Weiter"),
    (Key::MediaOrder, "Abfolge"),
    (Key::MediaInOrder, "Der Reihe nach"),
    (Key::MediaShuffled, "Zufällig"),
    (Key::MediaWhenShown, "Beim Anzeigen"),
    (Key::MediaRestart, "Von vorn"),
    (Key::MediaResume, "Fortsetzen"),
    (Key::MediaPlayOn, "Weiterlaufen"),
    (Key::MediaNoVideo, "Kein Video gewählt."),
    (Key::MediaVideos, "Videos"),
    (Key::MediaMoreVideos, "Und {count}\u{a0}weitere."),
    (Key::MediaOneVideo, "Die Liste hat nur ein Video"),
    (Key::MediaPlayingEarlier, "Laufendes Video nach vorn"),
    (Key::MediaPlayingLater, "Laufendes Video nach hinten"),
    (Key::MediaRemovePlaying, "Laufendes Video entfernen"),
    (Key::MediaPlayingFile, "Läuft, {number} von {count}: {name}"),
    (
        Key::MediaNotPlaying,
        "Läuft nicht: Die Playlist läuft, solange ihre Szene gezeigt wird.",
    ),
    (
        Key::MediaVideoBadPath,
        "Der Pfad einer Datei ist nicht nutzbar.",
    ),
    (Key::MediaPlaylistFull, "Die Playlist ist voll."),
    (Key::MediaNoAudio, "Keine Audiodatei gewählt."),
    (
        Key::MediaAudioHeard,
        "Zu hören über den Audiomixer, solange die Szene gezeigt wird. Dateien in WAV, \
         MP3, AAC, FLAC und WMA.",
    ),
    (Key::MediaChooseAudio, "Audiodatei wählen…"),
    (Key::SourceKindNetwork, "Netzwerkstream"),
    (Key::NetworkNoAddress, "Keine Adresse eingegeben."),
    (
        Key::NetworkHow,
        "Die Bilder einer http- oder https-Adresse, ohne deren Ton.",
    ),
    (Key::NetworkType, "Adresse eingeben…"),
    (Key::NetworkField, "Adresse des Streams"),
    (
        Key::NetworkRefused,
        "Geben Sie eine Adresse ein, die mit http:// oder https:// beginnt, ohne Namen \
         oder Passwort.",
    ),
    (Key::MediaSoundNone, "Diese Datei hat keinen Ton."),
    (
        Key::MediaSoundFormat,
        "Nicht zu hören: Dieser Computer hat keinen Decoder für den Ton dieser Datei.",
    ),
    (Key::MediaSoundMissing, "Nicht zu hören: Die Datei fehlt."),
    (
        Key::MediaSoundUnreadable,
        "Nicht zu hören: Der Ton dieser Datei war nicht lesbar.",
    ),
    (Key::MediaSoundOfFile, "{name}: {problem}"),
    (
        Key::MediaSoundNoRoom,
        "Nicht zu hören: Der Audiomixer hat keinen Platz für eine weitere Quelle. \
         Entfernen Sie eine in seiner Patchbay und wechseln Sie dann die Szene.",
    ),
];
