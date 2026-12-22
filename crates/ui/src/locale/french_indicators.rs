//! The French table of the resource indicators of the transport bar
//! (ADR-0207).

use super::Key;

/// The keys of the indicators whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::IndicatorSpoken, Key::IndicatorCaptionEncoder];

/// The keys of the indicators with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Names in a sentence, and the readout's accessible name.
    (Key::IndicatorNameEncoder, "encodeur"),
    (Key::IndicatorNameMemory, "mémoire"),
    (Key::IndicatorNameVram, "mémoire vidéo"),
    (Key::IndicatorNameDropped, "images perdues"),
    (Key::IndicatorNameDisk, "disque"),
    (Key::IndicatorSpoken, "{name} {value}"),
    (Key::IndicatorSpokenHigh, "{name} {value}, élevé"),
    (Key::IndicatorSpokenVeryHigh, "{name} {value}, très élevé"),
    (Key::IndicatorJoin, "{first}\u{a0}; {second}"),
    (
        Key::IndicatorReadout,
        "Open Record utilise {figures}. Affiche le détail.",
    ),
    (Key::IndicatorAlsoHigh, "Élevé aussi\u{a0}: {figures}."),
    // Captions.
    (Key::IndicatorCaptionEncoder, "Enc"),
    (Key::IndicatorCaptionDropped, "Pertes"),
    (Key::IndicatorCaptionDisk, "Disque"),
    // CPU and GPU.
    (Key::IndicatorProcessor, "le processeur"),
    (Key::IndicatorBusiestEngine, "son moteur le plus sollicité"),
    (
        Key::IndicatorBusyVeryHigh,
        "{label}\u{a0}: {what} est chargé à {system} au total\u{a0}; des images sont \
         probablement perdues. Fermez d’autres applications ou baissez les réglages de sortie.",
    ),
    (
        Key::IndicatorBusyHigh,
        "{label}\u{a0}: {what} est chargé à {system} au total\u{a0}; des images peuvent être \
         perdues. Fermez d’autres applications ou baissez les réglages de sortie.",
    ),
    (
        Key::IndicatorBusyBoth,
        "{label}\u{a0}: Open Record utilise {value}\u{a0}; {what} est chargé à {system} au \
         total.",
    ),
    (
        Key::IndicatorBusyOwn,
        "{label}\u{a0}: Open Record utilise {value}.",
    ),
    (
        Key::IndicatorBusySystem,
        "{label}\u{a0}: {what} est chargé à {system} au total.",
    ),
    (Key::IndicatorUnmeasured, "{label}\u{a0}: non mesuré."),
    // Memory and video memory.
    (
        Key::IndicatorMemoryInUse,
        "{used} sur {total} utilisés sur cet ordinateur",
    ),
    (
        Key::IndicatorMemoryFull,
        "Mémoire\u{a0}: {in_use}, presque tout\u{a0}; le système peut ralentir. Fermez \
         d’autres applications.",
    ),
    (
        Key::IndicatorMemoryBoth,
        "Mémoire\u{a0}: Open Record utilise {value}\u{a0}; {in_use}.",
    ),
    (
        Key::IndicatorMemoryOwn,
        "Mémoire\u{a0}: Open Record utilise {value}.",
    ),
    (Key::IndicatorMemorySystem, "Mémoire\u{a0}: {in_use}."),
    (
        Key::IndicatorMemoryUnmeasured,
        "Mémoire\u{a0}: non mesurée.",
    ),
    (
        Key::IndicatorVramUses,
        "Mémoire vidéo\u{a0}: Open Record utilise {value}.",
    ),
    (
        Key::IndicatorVramUnmeasured,
        "Mémoire vidéo\u{a0}: non mesurée.",
    ),
    // The encoder.
    (Key::IndicatorEncoder, "Encodeur\u{a0}: chargé à {value}."),
    (
        Key::IndicatorEncoderHigh,
        "Encodeur\u{a0}: chargé à {value}\u{a0}; des images peuvent être perdues. Baissez la \
         résolution, la fréquence d’images ou le préréglage de l’encodeur.",
    ),
    // Dropped frames.
    (Key::IndicatorNoFrame, "aucune image"),
    (Key::IndicatorOneFrame, "{count}\u{a0}image"),
    (Key::IndicatorFrames, "{count}\u{a0}images"),
    (
        Key::IndicatorDropped,
        "Images perdues\u{a0}: {counted} depuis le démarrage des sorties{share}.",
    ),
    (
        Key::IndicatorDroppedRising,
        "Images perdues\u{a0}: {counted} depuis le démarrage des sorties{share}, et cela \
         continue. Fermez d’autres applications ou baissez les réglages de sortie.",
    ),
    (
        Key::IndicatorDroppedMany,
        "Images perdues\u{a0}: {counted} depuis le démarrage des sorties{share}, beaucoup à \
         l’instant. Fermez d’autres applications ou baissez les réglages de sortie.",
    ),
    // Disk space.
    (
        Key::IndicatorDiskAmple,
        "Disque\u{a0}: {value} libres là où l’enregistrement est écrit.",
    ),
    (
        Key::IndicatorDiskLow,
        "Disque\u{a0}: {value} libres là où l’enregistrement est écrit, c’est peu\u{a0}; \
         l’enregistrement s’arrête avant que le disque soit plein.",
    ),
    (
        Key::IndicatorDiskCritical,
        "Disque\u{a0}: {value} libres, sous le seuil d’arrêt\u{a0}; l’enregistrement s’arrête \
         et garde son fichier.",
    ),
];
