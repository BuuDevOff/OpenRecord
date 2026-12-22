//! The French table of the upload and the relay (ADR-0179): their
//! section on the Destinations page of Settings.

use super::Key;

/// The keys of the upload and the relay with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::DestinationPlainRtmp,
        "RTMP n’est pas chiffré\u{a0}: la clé de stream peut être lue en chemin. Choisissez \
         RTMPS quand le service le propose.",
    ),
    (Key::UploadSection, "Envoi et relais"),
    (
        Key::UploadUnavailable,
        "L’envoi et le relais ne peuvent pas être réglés dans cette version.",
    ),
    (Key::UploadReading, "Lecture des réglages d’envoi…"),
    (
        Key::UploadReadFailed,
        "Impossible de lire les réglages d’envoi\u{a0}: {reason}",
    ),
    (Key::UploadSpeed, "Débit d’envoi (kb/s)"),
    (
        Key::UploadSpeedHelp,
        "Lancer le direct prévient avant de démarrer quand le direct demande davantage. \
         Laissez le champ vide si vous ne le connaissez pas.",
    ),
    (
        Key::UploadSpeedNotANumber,
        "Saisissez un nombre entier de kb/s, ou laissez le champ vide.",
    ),
    (
        Key::UploadSpeedOutOfRange,
        "Saisissez un nombre de 1 à {max}.",
    ),
    (Key::UploadSpeedSave, "Enregistrer le débit d’envoi"),
    (Key::UploadRelay, "Relais"),
    (
        Key::UploadRelayHelp,
        "Un relais est un serveur à vous qui reçoit le direct une fois et le transmet à vos \
         chaînes. Tant qu’il est activé, Lancer le direct n’envoie le direct qu’au relais.",
    ),
    (Key::UploadRelayUrl, "Adresse du serveur relais"),
    (
        Key::UploadRelayUrlHelp,
        "Une adresse rtmp:// ou rtmps://, sans la clé de stream.",
    ),
    (
        Key::UploadRelayUrlRefused,
        "Cette adresse ne peut pas être utilisée\u{a0}: {reason}.",
    ),
    (Key::UploadRelayKeyField, "Clé de stream du relais"),
    (
        Key::UploadRelayKeyNew,
        "Collez la clé de stream du relais, s’il en demande une",
    ),
    (
        Key::UploadRelayKeySaved,
        "Une clé est enregistrée\u{a0}; saisissez-en une autre pour la remplacer",
    ),
    (Key::UploadRelaySwitch, "Diffuser par le relais"),
    (
        Key::UploadRelaySwitchHelp,
        "Désactivé\u{a0}: Lancer le direct envoie le direct à chaque destination activée \
         lui-même.",
    ),
    (Key::UploadRelaySave, "Enregistrer le relais"),
    (Key::UploadRelayRemove, "Retirer le relais"),
    (
        Key::UploadSaved,
        "Enregistré. Lancer le direct l’utilise dès son prochain démarrage.",
    ),
    (
        Key::UploadNotSaved,
        "Impossible d’enregistrer la modification\u{a0}: {reason}",
    ),
    (
        Key::SearchWordsUpload,
        "Bande passante, débit, relais, rediffusion, serveur",
    ),
];
