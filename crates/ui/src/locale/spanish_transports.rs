//! The Spanish texts of `english_transports.rs`.

use super::Key;

/// The keys of SRT and WHIP with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TransportLatency, "Latencia (ms)"),
    (Key::TransportLatencyAutomatic, "Automática"),
    (
        Key::TransportLatencyHelp,
        "Cuánto espera el servidor a que se reenvíen los paquetes perdidos. Déjalo vacío para \
         {default}\u{a0}ms; con una mala conexión, usa unas cuatro veces el ping.",
    ),
    (Key::TransportLatencyWrong, "Escribe una latencia de {min} a {max}\u{a0}ms, o déjala vacía."),
    (
        Key::TransportSrtServer,
        "Escribe la dirección así: srt://servidor:puerto. SRT no tiene puerto habitual ni ruta.",
    ),
    (Key::TransportSrtKeyLength, "Usa 16, 24 o 32 para pbkeylen, o quítalo."),
    (Key::TransportSrtMode, "Open Record llama al servidor: usa una dirección sin otro modo."),
    (
        Key::TransportSrtSecret,
        "Pon la frase de contraseña en su campo y el ID de transmisión en el campo de la clave, no \
         aquí.",
    ),
    (Key::TransportSrtCarries, "SRT lleva video H.264 o HEVC y audio AAC. AV1 no pasa."),
    (Key::TransportCodec, "{protocol} no lleva video {codec}. Elige otro códec de video."),
    (
        Key::TransportWhipCarries,
        "WHIP lleva video H.264 y audio Opus. Deja los fotogramas B a 0 en Ajustes > Salida y \
         activa este destino antes de empezar una grabación: su sonido se codifica aparte.",
    ),
];
