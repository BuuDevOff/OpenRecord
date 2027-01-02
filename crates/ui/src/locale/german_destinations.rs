//! The German texts of `english_destinations.rs`.

use super::Key;

/// The keys of the Destinations page with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DestNoServer, "Kein Server festgelegt"),
    (Key::DestAutomaticServer, "Automatisch ({url})"),
    (Key::DestAdd, "Ziel hinzufügen"),
    (
        Key::DestUnreadable,
        "Ihre Ziele konnten nicht gelesen werden: {error}.",
    ),
    (Key::DestYours, "Ihre Ziele"),
    (
        Key::DestNone,
        "Noch keine Ziele. Fügen Sie für jede Plattform und jeden Server, auf denen Sie \
         streamen, eines hinzu; es erscheint hier und als Kanal unter „Produktion“.",
    ),
    (
        Key::DestCount,
        "{count} eingerichtet · {enabled} eingeschaltet",
    ),
    (Key::DestEdit, "Bearbeiten"),
    (Key::DestEditName, "{channel} bearbeiten"),
    (Key::DestRemove, "Entfernen"),
    (Key::DestRemoveName, "{channel} entfernen"),
    (Key::DestKeep, "Behalten"),
    (
        Key::DestRemoveQuestion,
        "{channel} von {platform} entfernen? Ein gespeicherter Schlüssel wird mitgelöscht.",
    ),
    (Key::DestUnknownPlatform, "Unbekannte Plattform"),
    (
        Key::DestMemoryNote,
        "Ziele und Streamschlüssel gehen verloren, wenn Open Record geschlossen wird.",
    ),
    (
        Key::DestSavedNote,
        "Ziele liegen in Ihrem Einstellungsordner, Streamschlüssel im Anmeldespeicher des \
         Systems.",
    ),
    (
        Key::DestSaveGone,
        "Dieses Ziel konnte nicht gespeichert werden: Es wurde inzwischen entfernt.",
    ),
    (
        Key::DestNotSaved,
        "Dieses Ziel konnte nicht gespeichert werden: {error}.",
    ),
    (Key::DestNoStorage, "Ziele lassen sich nicht speichern."),
    (
        Key::DestNotChanged,
        "Dieses Ziel konnte nicht geändert werden: {error}.",
    ),
    (
        Key::DestNotRemoved,
        "Dieses Ziel konnte nicht entfernt werden: {error}.",
    ),
    (Key::DestPasteKey, "Streamschlüssel einfügen"),
    (Key::DestPasteStreamId, "Stream-ID oder Schlüssel einfügen"),
    (Key::DestPasteToken, "Token einfügen"),
    (Key::DestSearch, "Plattformen suchen"),
    (Key::DestChannelPlaceholder, "Name unter „Produktion“"),
    (Key::DestChannel, "Kanal"),
    (Key::DestAddress, "Serveradresse"),
    (Key::DestPastePassphrase, "Passphrase einfügen"),
    (Key::DestSrtPassphrase, "SRT-Passphrase"),
    (Key::DestCancel, "Abbrechen"),
    (
        Key::DestDimmed,
        "Ausgegraute Plattformen brauchen eine Anmeldung statt eines Streamschlüssels und \
         lassen sich noch nicht hinzufügen.",
    ),
    (Key::DestPlatforms, "Plattformen"),
    (Key::DestPick, "Wählen Sie Ihre Plattform."),
    (
        Key::DestSignInOnly,
        "Braucht eine Anmeldung statt eines Streamschlüssels und lässt sich noch nicht \
         hinzufügen.",
    ),
    (Key::DestAllCategories, "Alle {count}"),
    (Key::DestCategories, "Kategorie der Plattform"),
    (
        Key::DestNoPlatforms,
        "Noch keine Plattformen aufgelistet. Nutzen Sie einen eigenen Server.",
    ),
    (
        Key::DestNoMatch,
        "Keine Plattform passt zu „{query}“. Versuchen Sie einen eigenen Server.",
    ),
    (
        Key::DestMatches,
        "{matched} von {total} Plattformen {matched:passt|passen} zu „{query}“.",
    ),
    (
        Key::DestKeyKept,
        "Leer lassen, um den gespeicherten Schlüssel zu behalten.",
    ),
    (Key::DestNoKeySaved, "Kein Schlüssel gespeichert. Optional."),
    (Key::DestOptional, "Optional."),
    (
        Key::DestKeyHelp,
        "Aus Ihrem Dashboard bei {platform}. Wird nie in die Zwischenablage kopiert.",
    ),
    (
        Key::DestPassphraseRemoved,
        "Die gespeicherte Passphrase wird beim Speichern gelöscht. Geben Sie eine ein, um \
         sie stattdessen zu ersetzen.",
    ),
    (
        Key::DestPassphraseKept,
        "Leer lassen, um die gespeicherte Passphrase zu behalten.",
    ),
    (
        Key::DestPassphraseHelp,
        "Nur wenn der Server verschlüsselt. {min} bis {max} Zeichen.",
    ),
    (
        Key::DestSignInNote,
        "{platform} braucht eine Anmeldung statt eines Streamschlüssels und lässt sich \
         hier noch nicht hinzufügen.",
    ),
    (Key::DestPassphrase, "Passphrase"),
    (
        Key::DestUrlHelp,
        "Aus Ihrem Dashboard bei {platform}, ohne den Streamschlüssel.",
    ),
    (Key::DestUrlHelpCustom, "Ohne den Streamschlüssel."),
    (Key::DestAutomaticRegion, "Automatisch: {region}"),
    (Key::DestCustomAddress, "Eigene Adresse"),
    (Key::DestTypedBelow, "Unten eingegeben"),
    (Key::DestEditTitle, "Ziel bearbeiten"),
    (
        Key::DestAddSummary,
        "Legen Sie Kanal, Server und Schlüssel fest.",
    ),
    (
        Key::DestEditSummary,
        "Ändern Sie Kanal, Server oder Schlüssel.",
    ),
    (Key::DestBack, "Zurück zu den Plattformen"),
    (Key::DestNew, "Neues Ziel"),
    (Key::DestForm, "Ziel"),
    (
        Key::DestChannelHelp,
        "Der unter „Produktion“ angezeigte Name.",
    ),
    (Key::DestProtocol, "Protokoll"),
    (Key::DestServer, "Server"),
    (Key::DestGuide, "Anleitung der Plattform öffnen"),
    (Key::DestGuideOpens, "Öffnet {url} in Ihrem Browser"),
    (Key::DestKeepPassphrase, "Passphrase behalten"),
    (Key::DestRemovePassphrase, "Passphrase entfernen"),
    (Key::DestSaving, "Wird gespeichert…"),
    (Key::DestSave, "Änderungen speichern"),
    (
        Key::DestAnyServer,
        "Beliebiger Server mit RTMP, RTMPS, SRT oder WHIP",
    ),
    (Key::DestPluginName, "Plugin"),
    (Key::DestPluginDetail, "Ein installiertes Plugin"),
    (Key::DestPluginChoice, "Welches Plugin"),
    (
        Key::DestPluginHelp,
        "Es bekommt Bild und Ton Ihres Streams, aber keinen Streamschlüssel. Es muss unter \
         Einstellungen > Plugins an sein. Solange der Stream über Ihr Relay läuft, bekommt \
         es nichts.",
    ),
    (Key::DestPluginNone, "Wählen Sie ein Plugin."),
    (
        Key::DestPluginNoneInstalled,
        "Kein installiertes Plugin darf Ihren Stream empfangen. Im Marketplace finden Sie \
         Plugins zum Installieren.",
    ),
    (
        Key::DestPluginMissing,
        "Nicht installiert oder nicht berechtigt, Ihren Stream zu empfangen",
    ),
    (
        Key::DestPluginTaken,
        "{channel} nutzt schon dieses Plugin, das nur einen Stream auf einmal nimmt.",
    ),
    (Key::DestRegionAccount, "Pro Konto"),
    (Key::DestRegionGlobal, "Weltweit"),
    (Key::DestRegionStream, "Pro Stream"),
    (
        Key::DestSecretInUrl,
        "Geheimnisse gehören ins Schlüsselfeld, nicht hierher.",
    ),
    (
        Key::DestSrtSecretInUrl,
        "Die Passphrase gehört in ihr Feld und die Stream-ID ins Schlüsselfeld, nicht \
         hierher.",
    ),
    (Key::DestKeyStream, "Streamschlüssel"),
    (Key::DestKeyStreamId, "Stream-ID oder Schlüssel"),
    (Key::DestKeyToken, "Token"),
    (
        Key::DestKeyCleared,
        "Der Schlüssel wurde nicht gespeichert, das Feld ist wieder leer. Fügen Sie ihn \
         erneut ein.",
    ),
    (
        Key::DestPassphraseCleared,
        "Die Passphrase wurde nicht gespeichert, das Feld ist wieder leer. Fügen Sie sie \
         erneut ein.",
    ),
    (Key::DestChannelEmpty, "Geben Sie einen Kanalnamen ein."),
    (Key::DestChannelTooLong, "Höchstens {max}\u{a0}Zeichen."),
    (
        Key::DestControlCharacters,
        "Entfernen Sie die Steuerzeichen.",
    ),
    (Key::DestTaken, "Für {platform} schon eingerichtet."),
    (
        Key::DestUrlEmpty,
        "Geben Sie eine Serveradresse ein, etwa {example}.",
    ),
    (Key::DestTooLong, "Zu lang: höchstens {max}\u{a0}Zeichen."),
    (Key::DestSpaces, "Ohne Leerzeichen eingeben."),
    (
        Key::DestAscii,
        "Nur ASCII. Schreiben Sie internationale Namen in Punycode (xn--).",
    ),
    (
        Key::DestScheme,
        "Die Adresse muss mit {scheme}:// beginnen.",
    ),
    (Key::DestWhipHttps, "WHIP braucht https://."),
    (
        Key::DestSchemeOther,
        "Beginnt mit {written}://. Wählen Sie {protocol} oder nutzen Sie {scheme}://.",
    ),
    (
        Key::DestSchemeWrong,
        "Adressen für {protocol} beginnen mit {scheme}://.",
    ),
    (
        Key::DestIpv6Open,
        "Schließen Sie die IPv6-Adresse mit ], etwa [2001:db8::1].",
    ),
    (
        Key::DestIpv6,
        "Schreiben Sie die IPv6-Adresse wie [2001:db8::1].",
    ),
    (Key::DestPort, "Nutzen Sie einen Port von 1 bis 65535."),
    (
        Key::DestHostMissing,
        "Nach {scheme}:// fehlt der Servername.",
    ),
    (
        Key::DestHost,
        "Im Servernamen sind nur Buchstaben, Ziffern, Punkte, Bindestriche und Unterstriche erlaubt.",
    ),
    (Key::DestSrtPort, "SRT braucht einen Port, etwa {example}."),
    (
        Key::DestPathMissing,
        "Nach dem Servernamen fehlt der Pfad, etwa {example}.",
    ),
    (
        Key::DestPassphraseEmpty,
        "Geben Sie eine Passphrase ein oder lassen Sie das Feld leer.",
    ),
    (
        Key::DestPassphraseLength,
        "Nutzen Sie {min} bis {max}\u{a0}Zeichen.",
    ),
    (Key::DestKeyMissing, "Streamschlüssel einfügen."),
    (
        Key::DestStreamIdMissing,
        "Fügen Sie Ihre Stream-ID oder Ihren Schlüssel ein.",
    ),
    (Key::DestTokenMissing, "Token einfügen."),
    (
        Key::DestKeySpaces,
        "Ohne Leerzeichen. Fügen Sie nur den Schlüssel ein.",
    ),
    (
        Key::DestStreamIdSpaces,
        "Ohne Leerzeichen. Fügen Sie nur die ID oder den Schlüssel ein.",
    ),
    (
        Key::DestTokenSpaces,
        "Ohne Leerzeichen. Fügen Sie nur das Token ein.",
    ),
    (Key::DestTitlePlaceholder, "Titel auf der Plattform"),
    (Key::DestStreamTitle, "Streamtitel"),
    (Key::DestCategoryPlaceholder, "Kennung auf der Plattform"),
    (Key::DestCategory, "Kategorie"),
    (
        Key::DestCustomNoTitle,
        "Ein eigener Server hat keinen Titel.",
    ),
    (
        Key::DestTitleApi,
        "Wird auf {platform} gesetzt, wenn Sie live gehen, sobald {platform} unter \
         Einstellungen > Konten verbunden ist. Bleibt das Feld leer, behält {platform} den \
         eigenen.",
    ),
    (
        Key::DestTitleNoApi,
        "Open Record hat keine offizielle API gefunden, die den Titel auf {platform} \
         setzt: Setzen Sie ihn auf {platform}.",
    ),
    (
        Key::DestTitleApiUnused,
        "Open Record kann die offizielle API von {platform} nicht für Titel nutzen: Setzen \
         Sie ihn auf {platform}.",
    ),
    (
        Key::DestTermsAllowed,
        "Gleichzeitig anderswo streamen: {platform} erlaubt es.",
    ),
    (
        Key::DestTermsConditions,
        "Gleichzeitig anderswo streamen: {platform} erlaubt es unter Bedingungen.",
    ),
    (
        Key::DestTermsForbidden,
        "Gleichzeitig anderswo streamen: {platform} verbietet es.",
    ),
    (
        Key::DestTermsUnknown,
        "Gleichzeitig anderswo streamen: Open Record hat keine Regel von {platform} \
         gefunden. Prüfen Sie die Bedingungen.",
    ),
    (
        Key::DestTermsSource,
        "Gelesen am {date}, Bedingungen ändern sich: {source}",
    ),
    (
        Key::DestTermsTwitch,
        "Das Publikum auf Twitch muss mindestens dieselbe Qualität und Aufmerksamkeit \
         bekommen wie das andere, nichts darf es zum anderen Stream schicken, und kein \
         Werkzeug darf den Chat der anderen Plattformen im Twitch-Stream zeigen. Ein \
         Exklusivvertrag mit Twitch geht vor.",
    ),
    (
        Key::DestTermsYoutube,
        "Die Hilfe von YouTube erklärt, wie man denselben Stream an mehrere Plattformen \
         zugleich sendet.",
    ),
    (
        Key::DestTermsKick,
        "Schalten Sie im Kick Partner Program den Multistreaming-Schalter von Kick ein, \
         solange Sie auch auf einer Plattform streamen, die vor allem am Computer gesehen \
         wird, etwa Twitch oder YouTube: Kick zahlt dann weniger. Das Clipping Program \
         erlaubt es gar nicht.",
    ),
    (
        Key::DestTermsTiktok,
        "Die gelesenen Seiten von TikTok nennen keine Regel für ein gewöhnliches LIVE. Sie \
         verbieten QR-Codes und Angaben zu anderen Plattformen im Bild, und die Richtlinie \
         von TikTok Shop für Thailand verbietet das Streamen anderswo während eines \
         Shop-LIVE.",
    ),
    (
        Key::DestTermsInstagram,
        "Laut Instagram darf Streaming-Software dorthin und an andere Plattformen senden.",
    ),
    (
        Key::DestTermsFacebook,
        "Die Live-Regeln von Facebook, die Hilfe zu Streaming-Software und die \
         Entwicklerrichtlinien sagen nichts dazu.",
    ),
    (
        Key::DestTermsX,
        "Laut der Hilfe von X kann ein Multistreaming-Dienst einen Stream an X und andere \
         Plattformen senden.",
    ),
    (
        Key::DestTermsLinkedin,
        "Laut der Hilfe von LinkedIn senden manche Streaming-Werkzeuge zugleich an \
         LinkedIn und eine andere Plattform.",
    ),
    (
        Key::DestTermsSteam,
        "Laut Steam muss ein Stream nicht exklusiv dort laufen.",
    ),
    (
        Key::DestTermsVimeo,
        "Die Hilfe von Vimeo erklärt, wie man ein Event zugleich an andere Plattformen \
         sendet.",
    ),
    (
        Key::DestTermsDailymotion,
        "Die Hilfe von Dailymotion erklärt, wie man zugleich dorthin und an andere \
         Plattformen streamt.",
    ),
    (
        Key::DestTermsMixcloud,
        "Das Blog von Mixcloud spricht nur von der eigenen stummen Vorschau auf Twitch und \
         Facebook, nicht vom vollen Stream anderswo.",
    ),
    (
        Key::DestTermsTelegram,
        "Die Bedingungen von Telegram und die Seite zu Livestreams sagen nichts dazu.",
    ),
    (
        Key::DestTermsHuya,
        "Die Vereinbarung von Huya für Streamer sagt nichts dazu. Die übrigen Regeln \
         wurden nicht gelesen, und ein Vertrag mit Huya oder einer Gilde kann es regeln.",
    ),
    (
        Key::DestTermsDouyu,
        "Ohne schriftliche Zustimmung verbietet die Streaming-Vereinbarung von Douyu, den \
         Stream an eine konkurrierende Plattform zu senden, etwa Huya, Douyin, Kuaishou \
         oder Twitch.",
    ),
    (
        Key::DestTermsWeibo,
        "Die Nutzungsvereinbarung von Weibo und die Seite zur Live-API sagen nichts dazu. \
         Die Vereinbarung zu Livestreams wurde nicht gefunden.",
    ),
    (
        Key::DestTermsNiconico,
        "Die eigene Software der Plattform, N Air, sendet einen Stream an mehrere Dienste \
         zugleich.",
    ),
    (
        Key::DestTermsOk,
        "Das Blog von Odnoklassniki erklärt, wie man seine Streams zugleich an andere \
         Plattformen sendet.",
    ),
    (
        Key::DestTermsRestream,
        "Die Bedingungen von Restream sagen nichts zum Streamen daneben. Jede Plattform, \
         an die es weiterleitet, behält ihre eigene Regel.",
    ),
    (
        Key::DestTermsCloudflare,
        "Cloudflare Stream kann einen Stream selbst an andere Plattformen weiterleiten.",
    ),
    (
        Key::DestTermsOwncast,
        "Der Server gehört Ihnen, und die Anleitung von Owncast nennt einen Weg, an \
         mehrere Orte zugleich zu streamen.",
    ),
    (Key::DestTitle, "Titel"),
    (Key::DestTitleHelp, "Bis zu {max}\u{a0}Zeichen, eine Zeile."),
    (
        Key::DestCategoryTwitch,
        "Die Nummer einer Twitch-Kategorie (ihre Game-ID).",
    ),
    (
        Key::DestCategoryYoutube,
        "Die Nummer einer YouTube-Videokategorie (ihre Kategorie-ID).",
    ),
    (
        Key::DestCategoryKick,
        "Die Nummer einer Kick-Kategorie (ihre Kategorie-ID).",
    ),
    (
        Key::DestCategoryX,
        "Die Kennung einer Live-Kategorie auf X, etwa gaming.",
    ),
    (
        Key::DestCategoryNotANumber,
        "Die Kategorie ist ihre Nummer auf der Plattform.",
    ),
    (
        Key::DestTitleBothNeeded,
        "Diese Plattform braucht Titel und Kategorie zusammen.",
    ),
    (
        Key::DestTitlePlatformMax,
        "Diese Plattform nimmt Titel bis {max}\u{a0}Zeichen.",
    ),
    (
        Key::DestTitleRefuses,
        "Diese Plattform lehnt {characters} im Titel ab.",
    ),
    (
        Key::DestTitleTooLong,
        "der Titel ist länger als {max}\u{a0}Zeichen",
    ),
    (
        Key::DestCategoryTooLong,
        "die Kategorie ist länger als {max}\u{a0}Zeichen",
    ),
    (
        Key::DestTitleControl,
        "der Titel muss eine Zeile ohne Steuerzeichen sein",
    ),
    (
        Key::DestCategoryControl,
        "die Kategorie ist eine Kennung ohne Leer- oder Steuerzeichen",
    ),
    (Key::DestAutomatic, "Automatisch"),
    (Key::DestCanvasNumber, "Leinwand {number}"),
    (Key::DestAutomaticCanvas, "Automatisch: {canvas}"),
    (Key::DestCanvasOff, "{canvas} (aus)"),
    (Key::DestCanvasGone, "Entfernte Leinwand"),
    (
        Key::DestBitrateHelpLimit,
        "kbit/s. Ohne Angabe gilt das dokumentierte Maximum von {platform}, \
         {max}\u{a0}kbit/s, oder weniger: Ziele mit derselben Leinwand teilen sich deren \
         Encoder, mit der niedrigsten Bitrate, die alle nehmen. Eine Wahl hier kann diesen \
         Computer einen weiteren Encoder kosten.",
    ),
    (
        Key::DestBitrateHelp,
        "kbit/s. Ohne Angabe wählt Open Record: Ziele mit derselben Leinwand teilen sich \
         deren Encoder, mit der niedrigsten Bitrate, die alle nehmen. Eine Wahl hier kann \
         diesen Computer einen weiteren Encoder kosten.",
    ),
    (
        Key::DestBitrateWhole,
        "Ganze kbit/s eingeben oder das Feld leer lassen.",
    ),
    (Key::DestBitrateTooLarge, "Die Bitrate ist zu hoch."),
    (Key::DestProgramBitrate, "mit der Programm-Bitrate"),
    (Key::DestAtMost, "mit höchstens {kbps}\u{a0}kbit/s"),
    (Key::DestProgramCodec, "dem Codec des Programms"),
    (
        Key::DestStreamsDisplay,
        "Streamt den Hauptbildschirm, {video} in {codec}: Der Software-Encoder dieses \
         Computers zeichnet die Leinwände nicht.",
    ),
    (
        Key::DestStreamsCanvas,
        "Streamt {canvas} mit {width}x{height}, {fps}\u{a0}FPS, {video} in {codec}, \
         {audio}.",
    ),
    (
        Key::DestStreamsSmaller,
        "Streamt {canvas}, vom Software-Encoder dieses Computers verkleinert (640x360 bei \
         einer Leinwand von 1920x1080, höchstens 30\u{a0}FPS), {video} in {codec}, \
         {audio}.",
    ),
    (Key::DestRoutedSound, "Ton aus dem Routing"),
    (Key::DestSoundAt, "Ton mit {kbps}\u{a0}kbit/s in {channels}"),
    (Key::DestFrameRate, "Bildrate"),
    (Key::DestAudioBitrate, "Audio-Bitrate (kbit/s)"),
    (Key::DestAudioChannels, "Audiokanäle"),
    (
        Key::DestLowerRate,
        "{platform} nimmt höchstens {max} Bilder pro Sekunde, daher werden {max} \
         gestreamt.",
    ),
    (Key::DestCanvas, "Leinwand"),
    (Key::DestVideoCodec, "Video-Codec"),
    (Key::DestStream, "Stream"),
    (Key::DestVideoBitrate, "Video-Bitrate"),
    (
        Key::DestLandscapeOnly,
        "{platform} dokumentiert nur Video im Querformat.",
    ),
    (
        Key::DestLargerThanDocumented,
        "{platform} dokumentiert bis zu {limit}; diese Leinwand hat {size}.",
    ),
    (Key::DestWhyGone, "das Ziel gibt es nicht mehr"),
    (Key::DestWhyPlatform, "die Plattform ist nicht im Katalog"),
    (Key::DestWhyChannel, "der Kanalname ist nicht erlaubt"),
    (
        Key::DestWhyProtocol,
        "{platform} dokumentiert keinen Empfang über {protocol}",
    ),
    (Key::DestWhyUrl, "die Serveradresse stimmt nicht"),
    (
        Key::DestWhyUrlNeeded,
        "diese Plattform vergibt die Server-URL pro Konto, Stream oder Event: Kopieren Sie \
         sie von der Plattform",
    ),
    (Key::DestWhyKey, "der Streamschlüssel stimmt nicht"),
    (Key::DestWhyPassphrase, "die SRT-Passphrase stimmt nicht"),
    (
        Key::DestWhyPassphraseSrt,
        "nur ein SRT-Ziel nimmt eine Passphrase",
    ),
    (
        Key::DestWhyOauth,
        "diese Plattform braucht eine Kontoanmeldung, die noch nicht verfügbar ist",
    ),
    (
        Key::DestWhyNoKey,
        "für dieses Ziel ist kein Streamschlüssel gespeichert",
    ),
    (
        Key::DestWhyStorage,
        "das Speichern ist gescheitert: {error}",
    ),
    (
        Key::DestWhyNoEncoder,
        "kein Encoder auf diesem Computer erzeugt Video zum Streamen",
    ),
    (
        Key::DestWhyNoCodec,
        "kein Encoder auf diesem Computer erzeugt {codec}; wählen Sie einen anderen Codec",
    ),
    (
        Key::DestWhyTooLarge,
        "kein Encoder für {codec} auf diesem Computer nimmt {size}; wählen Sie eine \
         kleinere Leinwand",
    ),
    (
        Key::DestWhyTooFast,
        "kein Encoder für {codec} auf diesem Computer schafft {fps} Bilder pro Sekunde in \
         dieser Größe; wählen Sie eine niedrigere Bildrate",
    ),
    (Key::DestWhyVideo, "Video"),
    (
        Key::DestWhyCanvasMissing,
        "die gewählte Leinwand gibt es nicht mehr; wählen Sie eine andere",
    ),
    (
        Key::DestWhyCanvasOff,
        "die Leinwand {name} ist ausgeschaltet; schalten Sie sie unter Einstellungen > \
         Video ein oder wählen Sie eine andere",
    ),
    (
        Key::DestWhyCodec,
        "{platform} nimmt nur H.264; {codec} geht nur an einen eigenen Server",
    ),
    (
        Key::DestWhyBitrateRange,
        "die Video-Bitrate muss zwischen {min} und {max}\u{a0}kbit/s liegen",
    ),
    (
        Key::DestWhyBitratePlatform,
        "{platform} nimmt höchstens {max}\u{a0}kbit/s Video",
    ),
    (
        Key::DestWhyRateRange,
        "die Bildrate muss zwischen 1 und {max} Bildern pro Sekunde liegen",
    ),
    (
        Key::DestWhyRatePlatform,
        "{platform} nimmt höchstens {max} Bilder pro Sekunde",
    ),
    (
        Key::DestWhyRateCanvas,
        "die Leinwand {name} zeichnet {fps} Bilder pro Sekunde; wählen Sie diese Bildrate \
         oder eine niedrigere",
    ),
    (
        Key::DestWhyAudioBitrate,
        "die Audio-Bitrate muss 64, 96, 128, 160, 192, 256 oder 320\u{a0}kbit/s sein",
    ),
];
