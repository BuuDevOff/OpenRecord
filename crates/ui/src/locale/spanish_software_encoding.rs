//! The Spanish texts of `english_software_encoding.rs`.

use super::Key;

/// The keys of encoding on the processor with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::SoftwareLargeMemory,
        "Este equipo codifica con su procesador: grabar y transmitir estos lienzos puede ocupar \
         hasta {needed}\u{a0}GB de memoria, de los que ahora hay {free}\u{a0}GB libres. Antes de \
         empezar, cierra otros programas, desactiva un lienzo o hazlo más pequeño.",
    ),
    (
        Key::SoftwareLargeMemorySmall,
        "Este equipo codifica con su procesador: grabar y transmitir estos lienzos puede ocupar \
         hasta {needed}\u{a0}GB de memoria, de los que ahora hay {free}\u{a0}GB libres. Antes de \
         empezar, cierra otros programas o desactiva un lienzo.",
    ),
    (
        Key::SoftwareBehind,
        "Este equipo no codifica lo bastante rápido: se omite el {percent}\u{a0}% de las imágenes.",
    ),
    (
        Key::SoftwareBehindFasterPreset,
        "El sonido está completo y una grabación se reproduce con normalidad. Para la próxima vez, \
         elige un preajuste más rápido en Ajustes > Salida, o un lienzo más pequeño o menos \
         fotogramas por segundo en Ajustes > Video.",
    ),
    (
        Key::SoftwareBehindSmallerPicture,
        "El sonido está completo y una grabación se reproduce con normalidad. Para la próxima vez, \
         elige un lienzo más pequeño o menos fotogramas por segundo en Ajustes > Video.",
    ),
    (
        Key::SoftwareBehindLessWork,
        "El sonido está completo y una grabación se reproduce con normalidad. Para la próxima vez, \
         elige menos fotogramas por segundo o desactiva un lienzo en Ajustes > Video, o cierra \
         otros programas. Ajustes > Salida explica por qué no se usa un codificador más rápido.",
    ),
];
