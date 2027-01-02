//! The Spanish texts of `english_upload.rs`.

use super::Key;

/// The keys of the upload and the relay with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::DestinationPlainRtmp,
        "RTMP no está cifrado: cualquiera en el camino puede leer la clave de transmisión. Elige \
         RTMPS cuando el servicio lo ofrezca.",
    ),
    (Key::UploadSection, "Subida y relé"),
    (
        Key::UploadUnavailable,
        "En esta versión no se pueden ajustar la subida ni el relé.",
    ),
    (Key::UploadReading, "Leyendo los ajustes de subida…"),
    (
        Key::UploadReadFailed,
        "No se pudieron leer los ajustes de subida: {reason}",
    ),
    (Key::UploadSpeed, "Velocidad de subida (kb/s)"),
    (
        Key::UploadSpeedHelp,
        "Transmitir en vivo te avisa cuando la transmisión necesita más. Déjalo vacío si no la \
         conoces.",
    ),
    (
        Key::UploadSpeedNotANumber,
        "Escribe un número entero de kb/s, o deja el campo vacío.",
    ),
    (
        Key::UploadSpeedOutOfRange,
        "Escribe un número de 1 a {max}.",
    ),
    (Key::UploadSpeedSave, "Guardar la velocidad de subida"),
    (Key::UploadRelay, "Relé"),
    (
        Key::UploadRelayHelp,
        "Tu propio servidor recibe la transmisión una vez y la reenvía a tus canales.",
    ),
    (Key::UploadRelayUrl, "URL del servidor de relé"),
    (
        Key::UploadRelayUrlHelp,
        "Una dirección rtmp:// o rtmps://, sin la clave de transmisión.",
    ),
    (
        Key::UploadRelayUrlRefused,
        "No se puede usar esta dirección: {reason}.",
    ),
    (Key::UploadRelayKeyField, "Clave de transmisión del relé"),
    (
        Key::UploadRelayKeyNew,
        "Pega la clave de transmisión del relé, si pide una",
    ),
    (
        Key::UploadRelayKeySaved,
        "Hay una clave guardada; escribe otra para reemplazarla",
    ),
    (Key::UploadRelaySwitch, "Transmitir a través del relé"),
    (
        Key::UploadRelaySwitchHelp,
        "Desactivado: Transmitir en vivo envía la transmisión directamente a cada destino activo.",
    ),
    (Key::UploadRelaySave, "Guardar el relé"),
    (Key::UploadRelayRemove, "Quitar el relé"),
    (
        Key::UploadSaved,
        "Guardado. Transmitir en vivo lo usará la próxima vez.",
    ),
    (
        Key::UploadNotSaved,
        "No se pudo guardar el cambio: {reason}",
    ),
    (
        Key::SearchWordsUpload,
        "Ancho de banda, velocidad, relé, retransmisión, servidor",
    ),
];
