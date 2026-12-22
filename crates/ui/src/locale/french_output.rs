//! The French table of the Output page's video encoder section
//! (ADR-0245).

use super::Key;

/// The keys of the encoder section whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[];

/// The keys of the encoder section with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OutputEncoderSection, "Encodeur vidéo"),
    (Key::OutputEncoderUnknown, "Cette version n’indique pas quel encodeur enregistre, ses réglages ne peuvent donc pas être choisis ici."),
    (Key::OutputEncoderReading, "Lecture des réglages de l’encodeur…"),
    (Key::OutputEncoderBackend, "Réglages de {name}."),
    (Key::OutputEncoderRate, "Contrôle du débit"),
    (Key::OutputEncoderRateCbr, "Débit constant"),
    (Key::OutputEncoderRateVbr, "Débit variable"),
    (Key::OutputEncoderRateCq, "Qualité constante"),
    (Key::OutputEncoderRateCqp, "QP constant"),
    (Key::OutputEncoderRateHelp, "Un débit constant convient au direct\u{a0}; une qualité constante convient à l’enregistrement."),
    (Key::OutputEncoderBitrate, "Débit (kbit/s)"),
    (Key::OutputEncoderBitrateHelp, "Le débit d’un débit constant, ou la moyenne d’un débit variable."),
    (Key::OutputEncoderPeak, "Pointe (kbit/s)"),
    (Key::OutputEncoderPeakHelp, "Le débit le plus haut d’un débit variable."),
    (Key::OutputEncoderPeakNotHeld, "Cet encodeur suit seulement la moyenne\u{a0}; il ne tient pas la pointe."),
    (Key::OutputEncoderQuality, "Qualité"),
    (Key::OutputEncoderQualityHelp, "De 0 à 51\u{a0}: plus bas est meilleur et plus lourd."),
    (Key::OutputEncoderKeyframe, "Intervalle des images clés (s)"),
    (Key::OutputEncoderKeyframeHelp, "Les plateformes de diffusion demandent une image clé toutes les 2 secondes."),
    (Key::OutputEncoderBFrames, "Images B"),
    (Key::OutputEncoderBFramesHelp, "Images rangées dans le désordre, jusqu’à {max}\u{a0}; 0 les désactive."),
    (Key::OutputEncoderNoBFrames, "Cet encodeur ne produit pas d’images B."),
    (Key::OutputEncoderPreset, "Préréglage"),
    (Key::OutputEncoderPresetFastest, "Le plus rapide"),
    (Key::OutputEncoderPresetFast, "Rapide"),
    (Key::OutputEncoderPresetBalanced, "Équilibré"),
    (Key::OutputEncoderPresetQuality, "Qualité"),
    (Key::OutputEncoderPresetBest, "Le meilleur"),
    (Key::OutputEncoderPresetHelp, "Sur cet encodeur\u{a0}: {parameters}."),
    (Key::OutputEncoderLowLatency, "Faible latence"),
    (Key::OutputEncoderLowLatencyHelp, "L’encodeur regarde le moins loin possible en avant, chaque image part donc plus tôt."),
    (Key::OutputEncoderEmpty, "Saisissez une valeur."),
    (Key::OutputEncoderNotANumber, "Saisissez un nombre entier."),
    (Key::OutputEncoderRange, "Saisissez un nombre de {min} à {max}."),
    (Key::OutputEncoderNotOffered, "Cet encodeur ne propose pas ce contrôle du débit."),
    (Key::OutputEncoderPeakBelow, "La pointe doit être au moins égale à la moyenne."),
    (Key::OutputEncoderSaved, "Les réglages de l’encodeur ont été enregistrés."),
    (Key::OutputEncoderNotSaved, "Impossible d’enregistrer les réglages de l’encodeur\u{a0}: {reason}."),
];
