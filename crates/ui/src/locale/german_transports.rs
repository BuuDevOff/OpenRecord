//! The German texts of `english_transports.rs`.

use super::Key;

/// The keys of SRT and WHIP with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TransportLatency, "Latenz (ms)"),
    (Key::TransportLatencyAutomatic, "Automatisch"),
    (
        Key::TransportLatencyHelp,
        "Wie lange der Server auf das erneute Senden verlorener Pakete wartet. Leer \
         bedeutet {default}\u{a0}ms; nehmen Sie bei schlechter Verbindung etwa das \
         Vierfache des Pings.",
    ),
    (
        Key::TransportLatencyWrong,
        "Geben Sie eine Latenz von {min} bis {max}\u{a0}ms ein oder lassen Sie sie weg.",
    ),
    (
        Key::TransportSrtServer,
        "Schreiben Sie die Adresse als srt://server:port. SRT hat keinen üblichen Port und \
         keinen Pfad.",
    ),
    (
        Key::TransportSrtKeyLength,
        "Nutzen Sie 16, 24 oder 32 für pbkeylen oder lassen Sie es weg.",
    ),
    (
        Key::TransportSrtMode,
        "Open Record ruft den Server: Nutzen Sie eine Adresse ohne anderen Modus.",
    ),
    (
        Key::TransportSrtSecret,
        "Die Passphrase gehört in ihr Feld und die Stream-ID ins Schlüsselfeld, nicht \
         hierher.",
    ),
    (
        Key::TransportSrtCarries,
        "SRT überträgt Video in H.264 oder HEVC und Ton in AAC. AV1 geht nicht.",
    ),
    (
        Key::TransportCodec,
        "{protocol} überträgt kein Video in {codec}. Wählen Sie einen anderen Video-Codec.",
    ),
    (
        Key::TransportWhipCarries,
        "WHIP überträgt Video in H.264 und Ton in Opus. Lassen Sie die B-Frames unter \
         Einstellungen > Ausgabe auf 0 und schalten Sie dieses Ziel ein, bevor Sie eine \
         Aufnahme starten: Sein Ton wird getrennt encodiert.",
    ),
];
