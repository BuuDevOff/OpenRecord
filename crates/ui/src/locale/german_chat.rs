//! The German texts of `english_chat.rs`.

use super::Key;

/// The keys of the chat panel and the chat widget with their German
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ChatTitleGlobal, "Globaler Chat"),
    (Key::ChatTitleProvider, "{provider}-Chat"),
    (Key::ChatHide, "Chat ausblenden"),
    (Key::ChatPin, "Chat anheften"),
    (Key::ChatUnpin, "Chat lösen"),
    (
        Key::ChatPinned,
        "Angeheftet: Der Chat bleibt offen, wenn ein anderes Panel aufgeht.",
    ),
    (Key::ChatNotConnected, "Kein Chat ist verbunden"),
    (
        Key::ChatNotConnectedBody,
        "Schalten Sie in den Einstellungen ein Ziel auf Twitch, YouTube oder Kick ein und \
         öffnen Sie den Chat dann erneut.",
    ),
    (Key::ChatNoMessages, "Noch keine Nachrichten"),
    (
        Key::ChatNoMessagesBody,
        "Neue Nachrichten erscheinen unten.",
    ),
    (Key::ChatNoMatch, "Keine Nachricht passt zu den Filtern."),
    (Key::ChatRemoved, "Nachricht entfernt."),
    (Key::ChatShowingLast, "Die letzten {count} Nachrichten."),
    (Key::ChatNewMessages, "Neue Nachrichten: {count}"),
    (
        Key::ChatChannelsJoined,
        "{joined} von {total} Chats verbunden.",
    ),
    (
        Key::ChatFailed,
        "{channel}: {reason} Klicken Sie auf „Wiederholen“.",
    ),
    (
        Key::ChatBadChannel,
        "{channel}: Dieser Kanalname gilt auf dieser Plattform nicht. Korrigieren Sie ihn \
         unter Einstellungen > Ziele und klicken Sie dann auf „Wiederholen“.",
    ),
    (
        Key::ChatSignedOut,
        "{channel}: Die Anmeldung dieses Kontos gilt nicht mehr, daher können Sie diesen \
         Chat lesen, aber nicht darin schreiben. Melden Sie sich unter Einstellungen > \
         Konten neu an und klicken Sie dann auf „Wiederholen“.",
    ),
    (Key::ChatTryAgain, "Wiederholen"),
    (
        Key::ChatReconnecting,
        "{channel}: nicht verbunden, Open Record versucht es weiter. {reason}",
    ),
    (
        Key::ChatSignInToUse,
        "{channel}: Melden Sie sich unter Einstellungen > Konten an, um diesen Chat zu \
         nutzen, und klicken Sie dann auf „Wiederholen“.",
    ),
    (
        Key::ChatNotSent,
        "{channel}: Ihre letzte Nachricht wurde nicht gesendet. {reason}",
    ),
    (
        Key::ChatWriteOnly,
        "{channel}: Open Record kann in diesem Chat schreiben, aber die Plattform lässt es \
         ihn nicht lesen.",
    ),
    (
        Key::ChatNotLive,
        "{channel}: Dieser Chat öffnet sich mit dem Livestream.",
    ),
    (Key::ChatBadgeBroadcaster, "Streamer"),
    (Key::ChatBadgeModerator, "Moderator"),
    (Key::ChatBadgeVip, "VIP"),
    (Key::ChatBadgeSubscriber, "Abonnent"),
    (Key::ChatBadgeVerified, "Verifiziert"),
    (Key::ChatAllPlatforms, "Alle Plattformen"),
    (Key::ChatSearch, "Nachrichten suchen"),
    (Key::ChatUser, "Nach Nutzer filtern"),
    (Key::ChatLinksAny, "Alle Nachrichten"),
    (Key::ChatLinksOnly, "Mit Links"),
    (Key::ChatLinksNone, "Ohne Links"),
    (Key::ChatEmotePictures, "Emote-Bilder"),
    (Key::ChatAvatars, "Profilbilder"),
    (
        Key::ChatPicturesNote,
        "Eingeschaltet werden Bilder von den Servern der Plattform geladen.",
    ),
    (Key::ChatAll, "Alle"),
    (Key::ChatSearchOpen, "Suchen und filtern"),
    (
        Key::ChatSearchActive,
        "Suchen und filtern: Ein Filter ist an",
    ),
    (Key::ChatOptions, "Bilder"),
    (Key::ChatLinks, "Links"),
    (Key::ChatClearFilters, "Filter löschen"),
    (Key::ChatOpenDestinations, "„Ziele“ öffnen"),
    (Key::ChatCount, "{count} / {max}"),
    (Key::ChatEmoji, "Emojis"),
    (Key::ChatEmojiSearch, "Emoji suchen"),
    (Key::ChatEmojiNone, "Kein Emoji gefunden."),
    (Key::ChatEmojiFound, "Ergebnisse"),
    (Key::ChatEmojiRecent, "Zuletzt"),
    (Key::ChatEmojiEmotes, "In diesem Chat gesehene Emotes"),
    (Key::ChatEmojiSmileys, "Smileys"),
    (Key::ChatEmojiGestures, "Gesten und Herzen"),
    (Key::ChatEmojiGaming, "Spiele und Feiern"),
    (Key::ChatEmojiNature, "Tiere und Natur"),
    (Key::ChatEmojiFood, "Essen und Trinken"),
    (Key::ChatEmojiObjects, "Objekte und Reisen"),
    (Key::ChatEmojiSymbols, "Symbole"),
    (Key::ChatSendTo, "Senden an:"),
    (
        Key::ChatNoTargets,
        "Fügen Sie in den Einstellungen ein Ziel hinzu, um in dessen Chat zu schreiben.",
    ),
    (Key::ChatReadOnly, "Nur lesen"),
    (Key::ChatMessage, "Nachricht schreiben"),
    (Key::ChatSend, "Senden"),
    (Key::ChatSent, "An alle gewählten Kanäle gesendet."),
    (
        Key::ChatSentToOthers,
        "An die anderen gewählten Kanäle gesendet.",
    ),
    (Key::ChatWriteFirst, "Zuerst eine Nachricht schreiben."),
    (
        Key::ChatTooLong,
        "Die Nachricht ist länger als {max} Zeichen.",
    ),
    (Key::ChatChooseTarget, "Wählen Sie einen Kanal zum Senden."),
    (Key::ChatOutcome, "{channel}: {reason}"),
    (Key::ChatReasonNotJoined, "Dieser Chat ist nicht verbunden."),
    (
        Key::ChatReasonReadOnly,
        "In diesem Chat können Sie nur lesen.",
    ),
    (
        Key::ChatReasonNotSignedIn,
        "Melden Sie sich bei dieser Plattform an, um in ihrem Chat zu schreiben.",
    ),
    (
        Key::ChatReasonTooLong,
        "Diese Plattform erlaubt höchstens {max} Zeichen.",
    ),
    (
        Key::ChatReasonRateLimited,
        "Zu viele Nachrichten: Warten Sie {seconds}\u{a0}s.",
    ),
    (
        Key::ChatReasonNetwork,
        "Der Chatserver war nicht erreichbar.",
    ),
    (
        Key::ChatReasonTls,
        "Die sichere Verbindung zum Chatserver kam nicht zustande.",
    ),
    (
        Key::ChatReasonCertificate,
        "Das Zertifikat des Chatservers ist nicht vertrauenswürdig.",
    ),
    (
        Key::ChatReasonRefused,
        "Der Chatserver hat die Verbindung abgelehnt.",
    ),
    (
        Key::ChatReasonProtocol,
        "Der Chatserver hat unerwartet geantwortet.",
    ),
    (Key::ChatReasonClosed, "Die Chatverbindung ist geschlossen."),
    (
        Key::ChatReasonInvalidChannel,
        "Dieser Kanalname gilt auf dieser Plattform nicht.",
    ),
    (
        Key::ChatReasonQuotaUsed,
        "Das Tageslimit der Plattform für diesen Chat ist aufgebraucht.",
    ),
    (
        Key::ChatReasonMessageRefused,
        "Die Plattform hat sie abgelehnt.",
    ),
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author} auf {platform} um {time}: {text}",
    ),
    (Key::SourceKindChatWidget, "Chat-Widget"),
];
