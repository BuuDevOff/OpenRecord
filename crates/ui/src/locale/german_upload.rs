//! The German texts of `english_upload.rs`.

use super::Key;

/// The keys of the upload and the relay with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::DestinationPlainRtmp,
        "RTMP ist nicht verschlüsselt: Jeder auf dem Weg kann den Streamschlüssel lesen. \
         Wählen Sie RTMPS, wenn der Dienst es anbietet.",
    ),
    (Key::UploadSection, "Upload und Relay"),
    (
        Key::UploadUnavailable,
        "In dieser Version lassen sich Upload und Relay nicht einstellen.",
    ),
    (Key::UploadReading, "Upload-Einstellungen werden gelesen…"),
    (
        Key::UploadReadFailed,
        "Die Upload-Einstellungen konnten nicht gelesen werden: {reason}",
    ),
    (Key::UploadSpeed, "Upload-Tempo (kb/s)"),
    (
        Key::UploadSpeedHelp,
        "„Live gehen“ warnt Sie, wenn der Stream mehr braucht. Lassen Sie das Feld leer, \
         wenn Sie es nicht wissen.",
    ),
    (
        Key::UploadSpeedNotANumber,
        "Geben Sie eine ganze Zahl in kb/s ein oder lassen Sie das Feld leer.",
    ),
    (
        Key::UploadSpeedOutOfRange,
        "Geben Sie eine Zahl von 1 bis {max} ein.",
    ),
    (Key::UploadSpeedSave, "Upload-Tempo speichern"),
    (Key::UploadRelay, "Relay"),
    (
        Key::UploadRelayHelp,
        "Ihr eigener Server empfängt den Stream einmal und leitet ihn an Ihre Kanäle \
         weiter.",
    ),
    (Key::UploadRelayUrl, "URL des Relay-Servers"),
    (
        Key::UploadRelayUrlHelp,
        "Eine Adresse mit rtmp:// oder rtmps://, ohne den Streamschlüssel.",
    ),
    (
        Key::UploadRelayUrlRefused,
        "Diese Adresse ist nicht nutzbar: {reason}.",
    ),
    (Key::UploadRelayKeyField, "Streamschlüssel des Relays"),
    (
        Key::UploadRelayKeyNew,
        "Streamschlüssel des Relays einfügen, falls es einen braucht",
    ),
    (
        Key::UploadRelayKeySaved,
        "Ein Schlüssel ist gespeichert; zum Ersetzen einen neuen eingeben",
    ),
    (Key::UploadRelaySwitch, "Über das Relay streamen"),
    (
        Key::UploadRelaySwitchHelp,
        "Aus: Der Stream geht direkt an jedes eingeschaltete Ziel.",
    ),
    (Key::UploadRelaySave, "Relay speichern"),
    (Key::UploadRelayRemove, "Relay entfernen"),
    (
        Key::UploadSaved,
        "Gespeichert. Gilt ab dem nächsten Stream.",
    ),
    (
        Key::UploadNotSaved,
        "Die Änderung konnte nicht gespeichert werden: {reason}",
    ),
    (
        Key::SearchWordsUpload,
        "Bandbreite, Tempo, Relay, Restream, Server",
    ),
];
