//! The French table of encoding on the processor (ADR-0349): the memory
//! it needs, said in Settings > Video, and the notification of an encoder
//! that does not keep up.

use super::Key;

/// The keys of encoding on the processor with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::SoftwareLargeMemory,
        "Cet ordinateur encode avec son processeur\u{a0}: enregistrer et diffuser ces canevas \
         peut prendre jusqu’à {needed}\u{a0}Go de mémoire, dont {free}\u{a0}Go sont libres \
         en ce moment. Avant de démarrer, fermez d’autres programmes, éteignez un canevas ou \
         réduisez-le.",
    ),
    (
        Key::SoftwareLargeMemorySmall,
        "Cet ordinateur encode avec son processeur\u{a0}: enregistrer et diffuser ces canevas \
         peut prendre jusqu’à {needed}\u{a0}Go de mémoire, dont {free}\u{a0}Go sont libres \
         en ce moment. Avant de démarrer, fermez d’autres programmes ou éteignez un canevas.",
    ),
    (
        Key::SoftwareBehind,
        "Cet ordinateur n’encode pas assez vite\u{a0}: {percent}\u{a0}% des images sont \
         laissées de côté.",
    ),
    (
        Key::SoftwareBehindFasterPreset,
        "Le son est complet, et un enregistrement se lit normalement. Pour le prochain \
         démarrage, choisissez un préréglage plus rapide dans Paramètres > Sortie, ou un \
         canevas plus petit ou moins d’images par seconde dans Paramètres > Vidéo.",
    ),
    (
        Key::SoftwareBehindSmallerPicture,
        "Le son est complet, et un enregistrement se lit normalement. Pour le prochain \
         démarrage, choisissez un canevas plus petit ou moins d’images par seconde dans \
         Paramètres > Vidéo.",
    ),
    (
        Key::SoftwareBehindLessWork,
        "Le son est complet, et un enregistrement se lit normalement. Pour le prochain \
         démarrage, choisissez moins d’images par seconde ou éteignez un canevas dans \
         Paramètres > Vidéo, ou fermez d’autres programmes. Paramètres > Sortie dit pourquoi \
         un encodeur plus rapide n’est pas utilisé.",
    ),
];
