//! The French table of the reasons a service gives for a failure (ADR-0294).

use super::Key;

/// The keys of the reasons a service gives for a failure with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What a failed read or save comes down to (ErrorCause).
    (Key::CauseDiskFull, "le disque est plein"),
    (Key::CauseAccessDenied, "le système a refusé l’accès"),
    (Key::CauseReadOnly, "le disque est en lecture seule"),
    (Key::CauseInUse, "un autre programme utilise le fichier"),
    (Key::CauseMissing, "le fichier ou le dossier n’existe plus"),
    (
        Key::CauseCredentialsLocked,
        "le coffre d’identifiants du système est verrouillé",
    ),
    (
        Key::CauseCredentialsUnavailable,
        "le coffre d’identifiants du système n’a pas répondu",
    ),
    (
        Key::CauseSecretUnreadable,
        "le secret enregistré ne peut pas être lu",
    ),
    (
        Key::CauseSecretTooLong,
        "le secret est plus long que ce qu’accepte le coffre d’identifiants",
    ),
    (
        Key::CauseNewerVersion,
        "le fichier vient d’une version plus récente d’Open Record",
    ),
    (
        Key::CauseUnreadable,
        "le fichier est endommagé ou n’est pas le bon",
    ),
    (Key::CauseTooLarge, "le fichier est trop volumineux"),
    (Key::CauseNotValid, "une valeur n’est pas permise"),
    (Key::CauseOffline, "le réseau n’a pas répondu"),
    (Key::CauseCancelled, "l’opération a été annulée"),
    (Key::CauseNotAvailable, "cette version ne sait pas le faire"),
    (
        Key::CauseOther,
        "le système ou un fichier l’a refusé, le journal en dit plus",
    ),
];
