//! The French table of what SRT and WHIP ask for in the destination form
//! (ADR-0312).

use super::Key;

/// The keys of SRT and WHIP with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TransportLatency, "Latence (ms)"),
    (Key::TransportLatencyAutomatic, "Automatique"),
    (
        Key::TransportLatencyHelp,
        "Le temps que le serveur laisse aux paquets perdus pour être renvoyés. Laissez vide \
         pour {default}\u{a0}ms\u{a0}; comptez environ quatre fois le ping sur une mauvaise \
         connexion.",
    ),
    (
        Key::TransportLatencyWrong,
        "Indiquez une latence de {min} à {max}\u{a0}ms, ou n’en mettez pas.",
    ),
    (
        Key::TransportSrtServer,
        "Écrivez l’adresse ainsi\u{a0}: srt://serveur:port. SRT n’a ni port habituel ni chemin.",
    ),
    (
        Key::TransportSrtKeyLength,
        "Utilisez 16, 24 ou 32 pour pbkeylen, ou enlevez-le.",
    ),
    (
        Key::TransportSrtMode,
        "C’est Open Record qui appelle le serveur\u{a0}: utilisez une adresse sans autre mode.",
    ),
    (
        Key::TransportSrtSecret,
        "Mettez la phrase secrète dans son champ et l’identifiant du flux dans celui de la \
         clé, pas ici.",
    ),
    (
        Key::TransportSrtCarries,
        "SRT transporte la vidéo H.264 ou HEVC et le son AAC. L’AV1 ne passe pas.",
    ),
    (
        Key::TransportCodec,
        "{protocol} ne transporte pas la vidéo {codec}. Choisissez un autre codec vidéo.",
    ),
    (
        Key::TransportWhipCarries,
        "WHIP transporte la vidéo H.264 et le son Opus. Laissez les images B à 0 dans \
         Paramètres > Sortie, et activez cette destination avant de lancer un \
         enregistrement\u{a0}: son audio est encodé à part.",
    ),
];
