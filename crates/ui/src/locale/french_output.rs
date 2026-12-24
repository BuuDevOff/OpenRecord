//! The French table of the Output page's video encoder section
//! (ADR-0245).

use super::Key;

/// The keys of the encoder section whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[];

/// The keys of the encoder section with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Le codec des enregistrements, sur la page Enregistrement (ADR-0343).
    (Key::OutputCodecLabel, "Codec des enregistrements"),
    (Key::OutputCodecUsual, "Habituel"),
    (
        Key::OutputCodecAv1Help,
        "AV1 est encodé par la carte graphique, à part de ce que diffuse le direct, à la \
         taille et à la fréquence du canevas. Le débit est celui choisi dans Paramètres, \
         Sortie\u{a0}; les images B ne sont pas utilisées. Le direct garde son codec habituel.",
    ),
    (
        Key::OutputCodecNoAv1,
        "Cette carte graphique n’encode pas en AV1\u{a0}: choisissez un autre codec. Une \
         GeForce RTX\u{a0}40 ou plus récente l’encode.",
    ),
    (
        Key::OutputCodecVp9Help,
        "VP9 est encodé par le processeur, à part de ce que diffuse le direct\u{a0}: \
         l’enregistrement fait donc au plus 1280×720 à 30\u{a0}images par seconde. Le débit \
         est celui choisi dans Paramètres, Sortie. Le direct garde son codec habituel.",
    ),
    (
        Key::OutputCodecNoVp9,
        "VP9 n’est pas proposé\u{a0}: cet ordinateur n’a pas d’encodeur pour lui. Il vient \
         avec Extensions vidéo VP9, dans le Microsoft Store\u{a0}; relancez Open Record une \
         fois l’extension installée.",
    ),
    (
        Key::RemuxNotVp9,
        "Les enregistrements en VP9 ne sont pas convertis\u{a0}: Open Record n’écrit pas de \
         VP9 dans un MP4 classique.",
    ),
    (Key::OutputEncoderSection, "Encodeur vidéo"),
    (Key::OutputEncoderUnknown, "Cette version n’indique pas quel encodeur enregistre, ses réglages ne peuvent donc pas être choisis ici."),
    (Key::OutputEncoderReading, "Lecture des réglages de l’encodeur…"),
    (Key::OutputEncoderBackend, "Réglages de {name}."),
    // Quel encodeur sert, et pourquoi les précédents ne servent pas.
    (Key::EncoderWhyNvenc, "Les vidéos sont encodées en H.264 par la carte graphique NVIDIA, avec NVENC."),
    (Key::EncoderWhyCard, "Les vidéos sont encodées en H.264 par la carte graphique {vendor}."),
    (Key::EncoderWhyOtherCard, "Les vidéos sont encodées en H.264 par la carte graphique."),
    (Key::EncoderWhyMicrosoft, "Les vidéos sont encodées en H.264 par le processeur, avec l’encodeur de Microsoft."),
    (Key::EncoderWhyAv1, "Les vidéos sont encodées en AV1 par le processeur, en petite taille."),
    (Key::EncoderWhyNoNvidia, "NVENC ne sert pas\u{a0}: aucune carte graphique NVIDIA n’a été trouvée."),
    (Key::EncoderWhyNvencNotOffered, "NVENC ne sert pas\u{a0}: la carte graphique NVIDIA ou son pilote ne le propose pas."),
    (Key::EncoderWhyNoHardware, "Aucune autre carte graphique ne propose d’encodeur H.264."),
    (Key::EncoderWhyCardNoDevice, "L’encodeur de la carte graphique {vendor} ne sert pas\u{a0}: la carte n’a pas pu être ouverte."),
    (Key::EncoderWhyOtherCardNoDevice, "L’encodeur de la carte graphique ne sert pas\u{a0}: la carte n’a pas pu être ouverte."),
    (Key::EncoderWhyCardNotOpened, "L’encodeur de la carte graphique {vendor} ne sert pas\u{a0}: il ne s’est pas ouvert."),
    (Key::EncoderWhyOtherCardNotOpened, "L’encodeur de la carte graphique ne sert pas\u{a0}: il ne s’est pas ouvert."),
    (Key::EncoderWhyNoMicrosoft, "L’encodeur H.264 de Microsoft n’est pas installé sur ce Windows."),
    (Key::EncoderWhyMicrosoftNotOpened, "L’encodeur H.264 de Microsoft ne sert pas\u{a0}: il ne s’est pas ouvert."),
    (Key::EncoderWhyChosenCardMissing, "La carte graphique choisie dans Paramètres > Avancé est absente\u{a0}: le choix automatique sert."),
    (Key::EncoderWhyChosenCardNotNvidia, "NVENC ne sert pas\u{a0}: la carte graphique choisie dans Paramètres > Avancé n’est pas une NVIDIA."),
    (Key::EncoderWhyChosenCardNoEncoder, "La carte graphique choisie dans Paramètres > Avancé ne propose pas d’encodeur H.264."),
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
