//! The German texts of `english_causes.rs`.

use super::Key;

/// The keys of the reasons a service gives for a failure with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CauseDiskFull, "der Datenträger ist voll"),
    (
        Key::CauseAccessDenied,
        "das System hat den Zugriff verweigert",
    ),
    (Key::CauseReadOnly, "der Datenträger ist schreibgeschützt"),
    (Key::CauseInUse, "ein anderes Programm nutzt die Datei"),
    (
        Key::CauseMissing,
        "die Datei oder den Ordner gibt es nicht mehr",
    ),
    (
        Key::CauseCredentialsLocked,
        "der Anmeldespeicher des Systems ist gesperrt",
    ),
    (
        Key::CauseCredentialsUnavailable,
        "der Anmeldespeicher des Systems hat nicht geantwortet",
    ),
    (
        Key::CauseSecretUnreadable,
        "das gespeicherte Geheimnis ist nicht lesbar",
    ),
    (
        Key::CauseSecretTooLong,
        "das Geheimnis ist länger, als der Anmeldespeicher erlaubt",
    ),
    (
        Key::CauseNewerVersion,
        "die Datei stammt aus einer neueren Version von Open Record",
    ),
    (
        Key::CauseUnreadable,
        "die Datei ist beschädigt oder die falsche",
    ),
    (Key::CauseTooLarge, "die Datei ist zu groß"),
    (Key::CauseNotValid, "ein Wert ist nicht erlaubt"),
    (Key::CauseOffline, "das Netzwerk hat nicht geantwortet"),
    (Key::CauseCancelled, "der Vorgang wurde abgebrochen"),
    (Key::CauseNotAvailable, "diese Version kann das nicht"),
    (
        Key::CauseOther,
        "das System oder eine Datei hat es abgelehnt",
    ),
];
