//! The German texts of `english_platforms.rs`.

use super::Key;

/// The keys of the platforms' restrictions in the destination form with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PlatformTwitch,
        "Regionale Server kommen aus der „Get Ingest Server“-API, und Video im Hochformat \
         braucht Dual-Format-Streaming mit Enhanced Broadcasting.",
    ),
    (
        Key::PlatformYoutube,
        "Die Server-URL steht pro Stream im Live Control Room, die erste Freischaltung \
         kann bis zu 24 Stunden dauern, und Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformTiktok,
        "Verlangt ein Alter von 18 Jahren oder die örtliche Volljährigkeit und je nach \
         Region eine bestimmte Zahl an Followern; TikTok liefert Server-URL und \
         Streamschlüssel, und weder das Protokoll noch Video im Hochformat ist \
         dokumentiert.",
    ),
    (
        Key::PlatformInstagram,
        "Der Live Producer ist auf instagram.com nur eingeschränkt verfügbar, der \
         Streamschlüssel ändert sich bei jeder Übertragung, und ob die RTMP-URL TLS nutzt, \
         sagt die Seite nicht.",
    ),
    (
        Key::PlatformKick,
        "Server-URL und Streamschlüssel gelten pro Kanal, nur H.264 mit CBR wird \
         angenommen, und Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformFacebook,
        "Die Stream-URL gilt pro Live-Video, eine Übertragung dauert höchstens 8 Stunden, \
         und Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformX,
        "RTMPS-Server-URL und Streamschlüssel gehören zu einer in X angelegten \
         Stream-Quelle, und Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformLinkedin,
        "Verlangt Zugang zu LinkedIn Live, Stream-URL und Schlüssel werden pro Event \
         erzeugt, und Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformSteam,
        "Verlangt ein uneingeschränktes Konto, dem das Spiel gehört, und die Berechtigung \
         „Broadcast Live“ oder die Teilnahme an der Store Broadcast Beta, gibt mit jedem \
         Token einen RTMP-Upload-Server ohne Angabe zu TLS und nimmt H.264 in 16:9 mit 30 \
         oder 60\u{a0}FPS bis 7000\u{a0}kbit/s CBR.",
    ),
    (
        Key::PlatformVimeo,
        "Verlangt einen Professional-, Studio- oder Enterprise-Tarif mit Events, die \
         Stream-URL gilt pro Event, SRT ist auf 1080p30 begrenzt, und Video im Hochformat \
         ist nicht dokumentiert.",
    ),
    (
        Key::PlatformDailymotion,
        "Dailymotion muss das Livestreaming für das Konto freischalten, Server-URLs gelten \
         pro Livestream, und Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformMixcloud,
        "Verlangt ein Abo von Mixcloud Pro, und Video im Hochformat ist nicht \
         dokumentiert.",
    ),
    (
        Key::PlatformTelegram,
        "RTMP-Server-URL und Streamschlüssel gelten pro Chat, und weder RTMP mit oder ohne \
         TLS noch Video im Hochformat ist dokumentiert.",
    ),
    (
        Key::PlatformHuya,
        "Externes Streaming muss zuerst in den Streamer-Einstellungen eingeschaltet \
         werden, die Push-Adresse gibt es beim Live-Gehen, und Video im Hochformat ist \
         nicht dokumentiert.",
    ),
    (
        Key::PlatformDouyu,
        "Nimmt jedes RTMP-Werkzeug mit einem festen Stream-Code pro Streamer, aber weder \
         die Server-URL noch Video im Hochformat ist dokumentiert.",
    ),
    (
        Key::PlatformSinaweibo,
        "Offen für verifizierte Konten von Medien und Behörden („Blue V“), mit zwei \
         Push-Adressen pro Livestream und ohne dokumentiertes Protokoll.",
    ),
    (
        Key::PlatformNiconico,
        "Übertragungs-URL und Streamschlüssel kommen aus den Einstellungen des \
         Übertragungswerkzeugs von niconico, und weder das Protokoll noch Video im \
         Hochformat ist dokumentiert.",
    ),
    (
        Key::PlatformOdnoklassniki,
        "Stream-URL und Schlüssel kommen aus den Video-Encoder-Einstellungen der Gruppe, \
         und weder das Protokoll noch Video im Hochformat ist dokumentiert.",
    ),
    (
        Key::PlatformRestream,
        "Regionale Server kommen aus der öffentlichen Serverliste von Restream, SRT \
         braucht bestimmte Bezahltarife und die von Restream erzeugte Passphrase, und \
         Video im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformAmazonIvs,
        "Server und Streamschlüssel werden pro Kanal vergeben, und SRT braucht eine \
         Passphrase, sofern der Kanal keinen unsicheren Empfang erlaubt.",
    ),
    (
        Key::PlatformAmazonIvsRealTime,
        "Sendet an eine Stage mit einem Teilnehmer-Token als Bearer-Token, nimmt H.264 bis \
         720p und 8,5\u{a0}Mbit/s und dokumentiert kein Video im Hochformat.",
    ),
    (
        Key::PlatformCloudflare,
        "Der Streamschlüssel gilt pro Live-Eingang, gesendet werden müssen 2 bis \
         14\u{a0}Mbit/s in H.264 mit geschlossenen GOPs von 2 bis 10 Sekunden, und Video \
         im Hochformat ist nicht dokumentiert.",
    ),
    (
        Key::PlatformOwncast,
        "Selbst gehostet: Die Server-URL ist die des eigenen Owncast-Servers, und der \
         Streamschlüssel wird in dessen Verwaltung festgelegt; Video im Hochformat ist \
         nicht dokumentiert.",
    ),
];
