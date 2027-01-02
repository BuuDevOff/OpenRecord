//! The German texts of `english_notices.rs`.

use super::Key;

/// The keys of system notifications with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::NoticeCentre, "Benachrichtigungen"),
    (Key::NoticeCentreOneNew, "Benachrichtigungen, 1 neue"),
    (Key::NoticeCentreManyNew, "Benachrichtigungen, {count} neue"),
    (
        Key::NoticeCentreOpens,
        "Öffnet die Benachrichtigungen zu Ereignissen im Hintergrund. {keys}.",
    ),
    (Key::NoticeHide, "Ausblenden"),
    (Key::NoticeDismiss, "Entfernen"),
    (Key::NoticeCopyDetails, "Details kopieren"),
    (Key::NoticeCopied, "Kopiert"),
    (Key::NoticeClearAll, "Alle entfernen"),
    (Key::NoticeCentreClose, "Benachrichtigungen schließen"),
    (
        Key::NoticeCentreEmpty,
        "Nichts Neues. Was im Hintergrund passiert, erscheint hier.",
    ),
    (Key::SystemNoticeReplaySaved, "Replay gespeichert"),
    (
        Key::SystemNoticeReplaySavedBody,
        "Es liegt im Aufnahmeordner.",
    ),
    (Key::SystemNoticeReplayFailed, "Replay nicht gespeichert"),
    (
        Key::SystemNoticeReplayFailedBody,
        "Den Grund nennt Open Record in seinem Fenster.",
    ),
    (Key::SystemNoticeRemuxDone, "Aufnahme umgewandelt"),
    (
        Key::SystemNoticeRemuxDoneBody,
        "Die umgewandelte Kopie ist in der Mediathek.",
    ),
    (Key::SystemNoticeRemuxFailed, "Aufnahme nicht umgewandelt"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "Die Aufnahme bleibt, wie sie war. Wandeln Sie sie in der Mediathek um, um den \
         Grund zu sehen.",
    ),
    (Key::SystemNoticeTitleNotSet, "Streamtitel nicht gesetzt"),
    (
        Key::SystemNoticeTitleNotSetBody,
        "Der Stream läuft weiter. Konto unter Einstellungen > Konten neu verbinden oder \
         Titel auf der Plattform setzen.",
    ),
    (
        Key::SystemNoticeTitleNoBroadcastBody,
        "Der Stream läuft weiter. Das Konto hat nicht genau eine Übertragung offen: Setzen \
         Sie den Titel auf der Plattform.",
    ),
    (
        Key::NotifyBroadcastNotOpened,
        "Keine Übertragung geöffnet: {channel} ({platform})",
    ),
    (
        Key::NotifyBroadcastNotOpenedOn,
        "Keine Übertragung auf {platform} geöffnet",
    ),
    (
        Key::SystemNoticeBroadcastNotOpened,
        "Keine Übertragung geöffnet",
    ),
    (
        Key::SystemNoticeBroadcastNotOpenedBody,
        "Der Stream wird gesendet, ist aber vielleicht nicht zu sehen: Öffnen Sie eine \
         Übertragung auf der Plattform.",
    ),
    (
        Key::SystemNoticeTitleRefusedBody,
        "Der Stream läuft weiter. Die Plattform lehnte Titel oder Kategorie ab: Prüfen Sie \
         beides in den Einstellungen.",
    ),
    (
        Key::SystemNoticeTitleUnreachableBody,
        "Der Stream läuft weiter. Keine Antwort der Plattform: Setzen Sie den Titel dort.",
    ),
    (
        Key::SystemNoticeChannelDropped,
        "Ein Livekanal ist ausgefallen",
    ),
    (
        Key::SystemNoticeChannelDroppedBody,
        "Open Record verbindet ihn neu oder hat ihn beendet. Den Grund nennt seine \
         Benachrichtigung.",
    ),
    (
        Key::SystemNoticeLowSpace,
        "Aufnahme beendet: Der Datenträger ist fast voll",
    ),
    (
        Key::SystemNoticeLowSpaceBody,
        "Schaffen Sie Platz, bevor Sie erneut aufnehmen.",
    ),
    (
        Key::SystemNoticeRecordingEnded,
        "Die Aufnahme hat von selbst geendet",
    ),
    (
        Key::SystemNoticeRecordingWriteBody,
        "Die Datei war nicht beschreibbar. Prüfen Sie Aufnahmeordner und Datenträger und \
         nehmen Sie dann erneut auf.",
    ),
    (
        Key::SystemNoticeRecordingStalledBody,
        "Der Datenträger nimmt keine Daten mehr an. Der Stream läuft weiter. Nehmen Sie \
         auf einen schnelleren auf.",
    ),
    (
        Key::SystemNoticeRecordingPipelineBody,
        "Bildaufnahme oder Encoder endete. Das Aufgenommene bleibt. Klicken Sie zum \
         Weitermachen auf „Aufnehmen“.",
    ),
    (
        Key::SystemNoticeSettingsAside,
        "Ihre Einstellungen waren nicht lesbar",
    ),
    (
        Key::SystemNoticeSettingsAsideBody,
        "Es gelten die Standardwerte. Wählen Sie Ihren Aufnahmeordner neu. Die alte Datei \
         wurde beiseitegelegt.",
    ),
    (
        Key::SystemNoticeChannelsAside,
        "Ihre Kanäle waren nicht lesbar",
    ),
    (
        Key::SystemNoticeChannelsAsideBody,
        "Die Liste ist leer. Fügen Sie Ihre Kanäle unter Einstellungen, „Ziele“ neu hinzu. \
         Die alte Datei bleibt erhalten.",
    ),
    (Key::SystemNoticeInputMissing, "Ein Audiogerät fehlt"),
    (
        Key::SystemNoticeInputMissingBody,
        "Aufnahme oder Stream läuft ohne es weiter. Schließen Sie es an oder sehen Sie \
         unter Einstellungen, „Audio“ nach.",
    ),
    (Key::SystemNoticeInputBack, "Ein Audiogerät ist zurück"),
    (
        Key::SystemNoticeInputBackBody,
        "Es wird wieder aufgenommen oder gestreamt. Was es verpasst hat, bleibt still.",
    ),
    (Key::SystemNoticeNoSound, "Aufnahme oder Stream ohne Ton"),
    (
        Key::SystemNoticeNoSoundBody,
        "Nur das Bild läuft weiter. Beenden, unter Einstellungen, „Audio“ nachsehen und \
         neu starten.",
    ),
    (Key::SystemNoticeNothingHeard, "Bisher ist nichts zu hören"),
    (Key::SystemNoticeNothingHeardBody, "Aufnahme oder Stream ist bisher still. Falls Ton da sein sollte, sehen Sie unter Einstellungen, „Audio“ nach."),
    (Key::NotifyInputMissing, "Kein Ton von {input}"),
    (Key::NotifyInputBack, "Ton von {input} ist zurück"),
    (
        Key::SystemNoticeAudioAside,
        "Ihre Audioeinstellungen waren nicht lesbar",
    ),
    (
        Key::SystemNoticeAudioAsideBody,
        "Es gelten Standardspuren und -eingänge. Legen Sie Ihre unter Einstellungen, \
         „Audio“ neu fest. Die alte Datei bleibt.",
    ),
    (
        Key::SettingsNewsNewer,
        "Ihre Einstellungen sind aus einer neueren Version",
    ),
    (
        Key::SettingsNewsNewerBody,
        "Änderungen gehen beim Beenden verloren. Aktualisieren Sie Open Record, um Ihre \
         Einstellungen zurückzubekommen.",
    ),
    (
        Key::SettingsNewsNotOpened,
        "Ihre Einstellungen ließen sich nicht öffnen",
    ),
    (
        Key::SettingsNewsNotOpenedBody,
        "Änderungen gehen beim Beenden verloren. Beenden Sie Open Record, warten Sie kurz \
         und starten Sie es neu.",
    ),
    (
        Key::SettingsNewsScenes,
        "Ihre Szenen ließen sich nicht öffnen",
    ),
    (
        Key::SettingsNewsScenesBody,
        "Sie bleiben erhalten, im Menü der Sammlungen. Sind sie aus einer neueren Version, \
         aktualisieren Sie Open Record.",
    ),
    (Key::SettingsNewsImported, "Einstellungen importiert"),
    (
        Key::SettingsNewsImportedBody,
        "Prüfen Sie Ordner, Geräte und Streamschlüssel. Die ersetzten Dateien bleiben \
         erhalten.",
    ),
    (Key::SettingsNewsReset, "Einstellungen zurückgesetzt"),
    (
        Key::SettingsNewsResetBody,
        "Es gelten wieder die Standardwerte. Die ersetzten Dateien bleiben erhalten.",
    ),
    (
        Key::SettingsNewsKeysLeftBody,
        "Einige Streamschlüssel ließen sich nicht löschen. Löschen Sie sie im \
         Anmeldespeicher des Systems.",
    ),
    (
        Key::SettingsNewsUnchanged,
        "Ihre Einstellungen sind unverändert",
    ),
    (
        Key::SettingsNewsUnreadableBody,
        "Der vorbereitete Import oder das Zurücksetzen ist beschädigt. Wiederholen Sie es \
         unter Einstellungen, „Erweitert“.",
    ),
    (
        Key::SettingsNewsPreparedNewerBody,
        "Eine neuere Version hat Import oder Zurücksetzen vorbereitet. Aktualisieren Sie \
         Open Record, um es anzuwenden.",
    ),
    (
        Key::SettingsNewsWaitsBody,
        "Import oder Zurücksetzen war nicht möglich. Open Record versucht es beim nächsten \
         Start erneut.",
    ),
    (
        Key::HotkeyOpensNotifications,
        "{keys} öffnet und schließt die Benachrichtigungen. Wählen Sie andere Tasten.",
    ),
    (Key::SystemNoticeDelayClip, "Ungesehenes gespeichert"),
    (
        Key::SystemNoticeDelayClipBody,
        "Was das Publikum des verzögerten Streams nicht gesehen hat, liegt im \
         Aufnahmeordner.",
    ),
    (
        Key::SystemNoticeDelayClipFailed,
        "Ungesehenes nicht gespeichert",
    ),
    (
        Key::SystemNoticeDelayClipFailedBody,
        "Es ließ sich nicht schreiben. Prüfen Sie den Aufnahmeordner und den freien \
         Speicherplatz.",
    ),
    (Key::SystemNoticeClipsNear, "Clips sind fast am Limit"),
    (
        Key::SystemNoticeClipsNearBody,
        "Die nächsten Clips schieben die ältesten in den Papierkorb. Favoriten bleiben. \
         Das Limit steht in den Einstellungen.",
    ),
    (Key::SystemNoticeClipsRemoved, "Älteste Clips verschoben"),
    (
        Key::SystemNoticeClipsRemovedBody,
        "Die Clips lagen über ihrem Limit. Die ältesten sind im Papierkorb.",
    ),
    (
        Key::SystemNoticeClipsNotRemoved,
        "Clips sind über ihrem Limit",
    ),
    (
        Key::SystemNoticeClipsNotRemovedBody,
        "Keiner ließ sich in den Papierkorb schieben. Löschen Sie welche in der Mediathek \
         oder ändern Sie das Limit.",
    ),
    (
        Key::NotifyTitleNotSet,
        "Titel nicht gesetzt: {channel} ({platform})",
    ),
    (
        Key::NotifyTitleNotSetOn,
        "Titel auf {platform} nicht gesetzt",
    ),
    (Key::GeneralNotifications, "Benachrichtigungen"),
    (
        Key::GeneralSystemNotices,
        "Systembenachrichtigungen anzeigen",
    ),
    (
        Key::GeneralSystemNoticesName,
        "Systembenachrichtigungen anzeigen, wenn Open Record nicht im Vordergrund ist",
    ),
    (
        Key::GeneralSystemNoticesHelp,
        "Ein gespeichertes Replay, ein ausgefallener Kanal, ein fehlendes Gerät oder eine \
         beendete Aufnahme, während Open Record im Hintergrund ist.",
    ),
    (
        Key::GeneralSystemNoticesUnavailable,
        "Diese Kopie kann keine Systembenachrichtigungen anzeigen: Sie wurde nicht mit dem \
         Setup von Open Record installiert, oder Benachrichtigungen sind in den \
         Systemeinstellungen aus. Sie erscheinen nur im Fenster.",
    ),
    (
        Key::GeneralSystemNoticesNotSaved,
        "Die Einstellung zu Benachrichtigungen konnte nicht gespeichert werden: {reason}",
    ),
    (
        Key::GeneralSystemNoticesRefused,
        "Benachrichtigungen von Open Record sind in den Systemeinstellungen aus: Sie \
         erscheinen nur im Fenster.",
    ),
    (Key::GeneralSystemNoticesOpen, "Systemeinstellungen öffnen"),
];
