//! The Spanish texts of `english_causes.rs`.

use super::Key;

/// The keys of the reasons a service gives for a failure with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CauseDiskFull, "el disco está lleno"),
    (Key::CauseAccessDenied, "el sistema denegó el acceso"),
    (Key::CauseReadOnly, "el disco es de solo lectura"),
    (Key::CauseInUse, "otro programa está usando el archivo"),
    (Key::CauseMissing, "el archivo o la carpeta ya no existe"),
    (
        Key::CauseCredentialsLocked,
        "el almacén de credenciales del sistema está bloqueado",
    ),
    (
        Key::CauseCredentialsUnavailable,
        "el almacén de credenciales del sistema no respondió",
    ),
    (
        Key::CauseSecretUnreadable,
        "no se puede leer el secreto guardado",
    ),
    (
        Key::CauseSecretTooLong,
        "el secreto es más largo de lo que admite el almacén de credenciales",
    ),
    (
        Key::CauseNewerVersion,
        "el archivo lo guardó una versión más reciente de Open Record",
    ),
    (
        Key::CauseUnreadable,
        "el archivo está dañado o no es el correcto",
    ),
    (Key::CauseTooLarge, "el archivo es demasiado grande"),
    (Key::CauseNotValid, "un valor no está permitido"),
    (Key::CauseOffline, "la red no respondió"),
    (Key::CauseCancelled, "la operación se canceló"),
    (Key::CauseNotAvailable, "esta versión no puede hacerlo"),
    (Key::CauseOther, "el sistema o un archivo lo rechazó"),
];
